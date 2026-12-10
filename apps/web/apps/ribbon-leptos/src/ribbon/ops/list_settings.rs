//! List settings (`ribbon::ops`): the dialog behind the ONE `listSettings` ribbon command
//! (DD-LIST, dialog D5 — OO's `ListSettingsDialog`, gate/dialogs/oo-contract.json). The
//! command name is NEW on purpose (ADR-F3): `bulletList` / `numberedList` /
//! `multilevelList` are ENGINE-mapped names — owning them here would shadow the engine —
//! so this module owns exactly `["listSettings"]` and the ribbon button is the honest
//! minimal surface (WO has no bullets dropdown to hang the entry on).
//!
//! Everything the dialog shows is engine truth: the prefill comes from
//! [`Doc::get_list_settings`] (the caret/selection's level as the model carries it —
//! numFmt/lvlText/start/lvlJc/suff/isLgl/ind, or the renderer's legacy synthesis for a
//! list with no definition), and OK composes ONE spec JSON that
//! [`Doc::apply_list_settings`] applies (patch the list's definition, mint a fresh
//! instance on "Restart list", stamp the selection's paragraphs). Fields the model does
//! not carry (the number's font, size, color — a level's `w:rPr` is not in
//! `DocxNumLevel`) are DECLARED deferred in the golden, never shown dead.

use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::dialog::{self, DialogSpec};
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;
use web_sys::Event;

/// The command names this module answers — exactly one, and deliberately NOT one of the
/// engine's list ops (`bulletList`, `numberedList`, `multilevelList` — ADR-F3).
pub const OWNED: &[&str] = &["listSettings"];

/// The dialog's id in the shell (the contract's key).
const DIALOG_ID: &str = "list";

/// Number formats the engine spells (`list_settings::format_counter`) — value = the OOXML
/// numFmt, text = how OO names them. The bullet glyphs are the renderer's own cycle
/// (level 0/1/2 → • ◦ ▪).
const NUMBER_FORMATS: &[(&str, &str)] = &[
    ("decimal", "1, 2, 3…"),
    ("lowerLetter", "a, b, c…"),
    ("upperLetter", "A, B, C…"),
    ("lowerRoman", "i, ii, iii…"),
    ("upperRoman", "I, II, III…"),
];
const BULLET_FORMATS: &[(&str, &str)] = &[
    ("bullet\u{2022}", "\u{2022}"),
    ("bullet\u{25E6}", "\u{25E6}"),
    ("bullet\u{25AA}", "\u{25AA}"),
];

thread_local! {
    /// Type: "number" | "bullet".
    static TYPE: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The Number format combo's value: a [`NUMBER_FORMATS`] numFmt or a
    /// `bullet<Glyph>` key from [`BULLET_FORMATS`].
    static FORMAT: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The edited level, 0-based ("0".."8").
    static LEVEL: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// "Start at" (the level's `w:start`, ≥ 1).
    static START: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// "Aligned at" — the number position in cm (empty = the engine's 18 pt gutter).
    static ALIGNED_AT: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// "Text indent" — the text position in cm (the level's `w:ind w:left`).
    static TEXT_INDENT: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The marker alignment (`w:lvlJc`): "left" | "center" | "right".
    static ALIGN: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// "Follow number with" (`w:suff`): "tab" | "space".
    static FOLLOW: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// "Include level number" (`w:isLgl` — the legal, arabic rendering).
    static INCLUDE_LEVEL: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// "Restart list" — OK mints a fresh `w:num` instance instead of editing the list's.
    static RESTART: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
}

fn sig_str(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<String>>>>) -> RwSignal<String> {
    cell.with(Cell::get).expect("dialog signals created by Panel")
}
fn sig_bool(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<bool>>>>) -> RwSignal<bool> {
    cell.with(Cell::get).expect("dialog signals created by Panel")
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    match cmd.command {
        "listSettings" => match open_dialog(ui) {
            Ok(s) => Some(Ok(s)),
            Err(e) => Some(Err(e)),
        },
        // A name in OWNED without an arm above would silently fall through — never let
        // that pass as a fake success or as `None`.
        _ => Some(Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        ))),
    }
}

fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// Twips → the cm text a number field shows (2 decimals, trailing ".00" trimmed — the
/// paragraph dialog's prefill shape).
fn cm_text(twips: serde_json::Value) -> String {
    twips
        .as_i64()
        .map(|v| {
            let mut s = format!("{:.2}", dialog::twips_to_cm(v as i32));
            if s.ends_with("00") {
                s.truncate(s.len() - 3);
            }
            s
        })
        .unwrap_or_default()
}

/// The engine's level values for the caret paragraph (`get_list_settings`), mapped onto
/// the fields. A level with no definition (a plain paragraph, or a legacy synthesized
/// list) prefills the defaults the engine itself would keep drawing.
fn prefill(ui: &Ui) {
    let s: serde_json::Value =
        serde_json::from_str(&ui.doc().get_list_settings().unwrap_or_default()).unwrap_or_default();
    let fmt = s["num_fmt"].as_str().unwrap_or("decimal");
    let glyph = s["lvl_text"].as_str().unwrap_or("\u{2022}");
    let type_sig = sig_str(&TYPE);
    let format_sig = sig_str(&FORMAT);
    let bullet = matches!(fmt, "bullet" | "none");
    type_sig.set(if bullet { "bullet".into() } else { "number".into() });
    format_sig.set(if bullet {
        BULLET_FORMATS
            .iter()
            .find(|(_, text)| *text == glyph)
            .map(|(v, _)| v.to_string())
            .unwrap_or_else(|| "bullet\u{2022}".into())
    } else {
        NUMBER_FORMATS
            .iter()
            .find(|(v, _)| *v == fmt)
            .map(|(v, _)| v.to_string())
            .unwrap_or_else(|| "decimal".into())
    });
    sig_str(&LEVEL).set(s["ilvl"].as_u64().unwrap_or(0).to_string());
    sig_str(&START).set(s["start"].as_u64().unwrap_or(1).to_string());
    sig_str(&TEXT_INDENT).set(cm_text(s["indent_left"].clone()));
    // "Aligned at" = the marker position: left − hanging (the engine's default gutter is
    // 360 twips when the level carries no hanging).
    let at = match (s["indent_left"].as_i64(), s["indent_hanging"].as_i64()) {
        (Some(left), Some(h)) => Some(left - h),
        (Some(left), None) if bullet => Some(left - 360),
        _ => None,
    };
    sig_str(&ALIGNED_AT).set(cm_text(at.map(|v| serde_json::json!(v)).unwrap_or_default()));
    sig_str(&ALIGN).set(
        s["lvl_jc"]
            .as_str()
            .unwrap_or("left")
            .to_string(),
    );
    sig_str(&FOLLOW).set(
        if s["suff"].as_str() == Some("space") {
            "space"
        } else {
            "tab"
        }
        .to_string(),
    );
    sig_bool(&INCLUDE_LEVEL).set(s["is_lgl"].as_bool().unwrap_or(false));
    sig_bool(&RESTART).set(false);
}

/// `listSettings`: open the dialog on the caret paragraph (prefilled from the model).
fn open_dialog(ui: &Ui) -> Result<String, String> {
    if TYPE.with(Cell::get).is_none() {
        return Err("the list-settings dialog is not mounted".into());
    }
    prefill(ui);
    dialog::open(DialogSpec {
        id: DIALOG_ID,
        title: "List settings",
        tabs: &[],
    });
    Ok("listSettings ok (dialog open)".into())
}

/// The composed spec JSON — engine units (0-based level, twips, raw OOXML numFmt), one
/// shape: the engine's `apply_list_settings` contract. An empty "Text indent" keeps the
/// engine's default geometry (360 twips + 360 per level).
fn compose_spec() -> Result<String, String> {
    let type_sig = sig_str(&TYPE).get();
    let format = sig_str(&FORMAT).get();
    let (num_fmt, lvl_text) = if type_sig == "bullet" {
        let glyph = BULLET_FORMATS
            .iter()
            .find(|(v, _)| *v == format)
            .map(|(_, text)| *text)
            .unwrap_or("\u{2022}");
        ("bullet".to_string(), glyph.to_string())
    } else if NUMBER_FORMATS.iter().any(|(v, _)| *v == format) {
        (format.clone(), "%1.".to_string())
    } else {
        return Err(format!("\"{format}\" is not a number format"));
    };
    let level: u32 = sig_str(&LEVEL).get().trim().parse().unwrap_or(0).min(8);
    let start: u32 = sig_str(&START)
        .get()
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("\"{}\" is not a start value", sig_str(&START).get()))?
        .max(1);
    let indent = match sig_str(&TEXT_INDENT).get().trim().parse::<f64>() {
        Ok(cm) => dialog::cm_to_twips(cm),
        Err(_) => 360 + 360 * level as i32, // the engine's own default geometry
    };
    let at = sig_str(&ALIGNED_AT)
        .get()
        .trim()
        .parse::<f64>()
        .ok()
        .map(dialog::cm_to_twips);
    let spec = serde_json::json!({
        "numFmt": num_fmt,
        "lvlText": lvl_text,
        "level": level,
        "start": start,
        "indent": indent,
        "at": at,
        "align": sig_str(&ALIGN).get(),
        "follow": sig_str(&FOLLOW).get(),
        "includeLevel": sig_bool(&INCLUDE_LEVEL).get(),
        "restart": sig_bool(&RESTART).get(),
    });
    Ok(spec.to_string())
}

/// The dialog's OK: apply the composed spec (one undo step), refresh, close. Errors
/// surface on the status line and the dialog STAYS (nothing is faked).
fn on_ok(ui: &Ui) {
    let applied = (|| -> Result<String, String> {
        let spec = compose_spec()?;
        let layout = ui.doc().apply_list_settings(&spec)?;
        ui.refresh(&layout);
        Ok(format!(
            "listSettings ok ({} {} at level {})",
            sig_str(&TYPE).get(),
            sig_str(&FORMAT).get(),
            sig_str(&LEVEL).get()
        ))
    })();
    match applied {
        Ok(status) => {
            ui.status.set(status);
            dialog::close();
        }
        Err(e) => ui.status.set(format!("listSettings failed — {e}")),
    }
}

/// The dialog's look over the shell's classes — number inputs and the preview strip.
/// Tokens from styles/ops-theme.css. (The styles/ directory is outside this task's file
/// scope, so the rules ride the module's own <style>, exactly the page-setup dialogs'
/// DIALOG_CSS pattern.)
const CSS: &str = "#dialog-list .dlg-row input[type=number] { flex: 0 0 84px; min-width: 0; height: 26px; box-sizing: border-box; padding: 0 6px; border: 1px solid #b5b5b5; border-radius: 2px; font: inherit; background: #fff; user-select: text; }\
#dialog-list .dlg-row select { flex: 1; min-width: 150px; height: 26px; box-sizing: border-box; padding: 0 6px; border: 1px solid #b5b5b5; border-radius: 2px; font: inherit; background: #fff; }\
#list-preview { flex: 1; height: 30px; line-height: 30px; padding: 0 10px; border: 1px solid #b5b5b5; border-radius: 2px; background: #fff; color: #333; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }";

/// The preview line's text: the marker the engine will draw for these settings plus a
/// sample word — the one honest "what will this look like" the canvas can spell.
fn preview_text() -> String {
    let type_sig = sig_str(&TYPE).get();
    let format = sig_str(&FORMAT).get();
    let marker = if type_sig == "bullet" {
        BULLET_FORMATS
            .iter()
            .find(|(v, _)| *v == format)
            .map(|(_, text)| text.to_string())
            .unwrap_or_else(|| "\u{2022}".into())
    } else {
        let start: u32 = sig_str(&START).get().trim().parse().unwrap_or(1).max(1);
        let fmt = NUMBER_FORMATS
            .iter()
            .find(|(v, _)| *v == format)
            .map(|(v, _)| *v)
            .unwrap_or("decimal");
        let spelled = match fmt {
            "lowerLetter" | "upperLetter" => {
                // 1→a … (the engine's spreadsheet letters)
                let mut n = start;
                let mut out = Vec::new();
                while n > 0 {
                    out.push(b'a' + ((n - 1) % 26) as u8);
                    n = (n - 1) / 26;
                }
                let s = String::from_utf8(out.into_iter().rev().collect()).unwrap_or_default();
                if fmt == "upperLetter" { s.to_uppercase() } else { s }
            }
            "lowerRoman" | "upperRoman" => {
                const PAIRS: [(u32, &str); 13] = [
                    (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"),
                    (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"),
                    (5, "V"), (4, "IV"), (1, "I"),
                ];
                let mut n = start;
                let mut out = String::new();
                for (v, sym) in PAIRS {
                    while n >= v {
                        out.push_str(sym);
                        n -= v;
                    }
                }
                if fmt == "lowerRoman" { out.to_lowercase() } else { out }
            }
            _ => start.to_string(),
        };
        format!("{spelled}.")
    };
    format!("{marker}  Sample text")
}

/// A cm number field (the OO spinners).
fn cm_field(id: &'static str, label: &'static str, sig: RwSignal<String>) -> impl IntoView {
    let on_input = move |e: Event| sig.set(event_target_value(&e));
    view! {
        <label for=id>{label}</label>
        <input type="number" id=id step="0.1" min="0"
            prop:value=move || sig.get()
            on:input=on_input
        />
    }
}

/// A checkbox with its label.
fn check_field(id: &'static str, label: &'static str, sig: RwSignal<bool>) -> impl IntoView {
    let on_change = move |e: Event| {
        let checked = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|i| i.checked())
            .unwrap_or(false);
        sig.set(checked);
    };
    view! {
        <div class="dlg-check">
            <input type="checkbox" id=id prop:checked=move || sig.get() on:change=on_change />
            <label for=id>{label}</label>
        </div>
    }
}

/// A select with its label; `options` = (value, text).
fn select_field(
    id: &'static str,
    label: &'static str,
    sig: RwSignal<String>,
    options: &[(&'static str, &'static str)],
) -> impl IntoView {
    let on_input = move |e: Event| sig.set(event_target_value(&e));
    view! {
        <label for=id>{label}</label>
        <select id=id prop:value=move || sig.get() on:input=on_input>
            {options.iter().map(|(v, text)| view! { <option value=*v>{*text}</option> }).collect_view()}
        </select>
    }
}

/// The registered dialog form. ids = the contract's `wo` selectors; every input has a
/// real `<label for>`.
fn dialog_body(_ui: Ui) -> AnyView {
    let type_sig = sig_str(&TYPE);
    let on_type = move |e: Event| {
        let next = event_target_value(&e);
        type_sig.set(next.clone());
        // The format combo follows the type: snap to the family's first entry so the
        // value is always one the engine spells (a stale "lowerLetter" under a bullet
        // would compose a bullet with a counter mask).
        sig_str(&FORMAT).set(
            if next == "bullet" {
                BULLET_FORMATS[0].0.to_string()
            } else {
                NUMBER_FORMATS[0].0.to_string()
            },
        );
    };
    let preview = move || preview_text();
    view! {
        <style>{CSS}</style>
        <div class="dlg-row">
            <label for="list-type">"Type"</label>
            <select id="list-type" prop:value=move || type_sig.get() on:input=on_type>
                <option value="number">"Number"</option>
                <option value="bullet">"Bullet"</option>
            </select>
        </div>
        <div class="dlg-row">
            // The Number format combo follows the type (OO shows one combo; the glyph
            // entries are the bullet cycle, the numbered entries the counter families).
            {move || {
                let sig = sig_str(&FORMAT);
                let on_input = move |e: Event| sig.set(event_target_value(&e));
                let formats: Vec<(&'static str, &'static str)> = if type_sig.get() == "bullet" {
                    BULLET_FORMATS.to_vec()
                } else {
                    NUMBER_FORMATS.to_vec()
                };
                view! {
                    <label for="list-format">"Number format"</label>
                    <select id="list-format" prop:value=move || sig.get() on:input=on_input>
                        {formats
                            .iter()
                            .map(|(v, text)| view! { <option value=*v>{*text}</option> })
                            .collect_view()}
                    </select>
                }
            }}
            {select_field(
                "list-level",
                "Select level",
                sig_str(&LEVEL),
                &[
                    ("0", "Level 1"),
                    ("1", "Level 2"),
                    ("2", "Level 3"),
                    ("3", "Level 4"),
                    ("4", "Level 5"),
                    ("5", "Level 6"),
                    ("6", "Level 7"),
                    ("7", "Level 8"),
                    ("8", "Level 9"),
                ],
            )}
        </div>
        <div class="dlg-row">
            <label for="list-start">"Start at"</label>
            <input type="number" id="list-start" step="1" min="1"
                prop:value=move || sig_str(&START).get()
                on:input=move |e: Event| sig_str(&START).set(event_target_value(&e))
            />
            {cm_field("list-align-at", "at", sig_str(&ALIGNED_AT))}
            {cm_field("list-indent", "Text indent", sig_str(&TEXT_INDENT))}
        </div>
        <div class="dlg-row">
            {select_field("list-align", "Alignment", sig_str(&ALIGN), &[("left", "Left"), ("center", "Center"), ("right", "Right")])}
            {select_field("list-follow", "Follow number with", sig_str(&FOLLOW), &[("tab", "Tab character"), ("space", "Space")])}
        </div>
        <div class="dlg-row">
            {check_field("list-include-level", "Include level number", sig_bool(&INCLUDE_LEVEL))}
            {check_field("list-restart", "Restart list", sig_bool(&RESTART))}
        </div>
        <div class="dlg-row">
            <div id="list-preview" role="img" aria-label="Preview" title="List preview">{preview}</div>
        </div>
    }
    .into_any()
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    // The dialog signals are created ONCE (the `PanelState` pattern); the body + OK hook
    // join the shell like every sibling dialog's.
    TYPE.set(Some(RwSignal::new("number".to_string())));
    FORMAT.set(Some(RwSignal::new("decimal".to_string())));
    LEVEL.set(Some(RwSignal::new("0".to_string())));
    START.set(Some(RwSignal::new("1".to_string())));
    ALIGNED_AT.set(Some(RwSignal::new(String::new())));
    TEXT_INDENT.set(Some(RwSignal::new(String::new())));
    ALIGN.set(Some(RwSignal::new("left".to_string())));
    FOLLOW.set(Some(RwSignal::new("tab".to_string())));
    INCLUDE_LEVEL.set(Some(RwSignal::new(false)));
    RESTART.set(Some(RwSignal::new(false)));
    dialog::register_body(DIALOG_ID, dialog_body);
    dialog::register_on_ok(DIALOG_ID, on_ok);

    view! { <div class="ops-panel" id="ops-list-settings"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_commands_are_exactly_the_module_contract() {
        assert!(owns("listSettings"));
        // The engine's list op names are NOT ours (ADR-F3: owning them would shadow the
        // engine and trip ops::tests::only_sanctioned_names_shadow_the_engine).
        for c in ["bulletList", "numberedList", "multilevelList", "bullet-list", "ordered-list", ""] {
            assert!(!owns(c), "`{c}` must NOT be owned by the list-settings module");
        }
    }

    /// The spec composition: engine units, the format families mapped, empty fields on
    /// the engine's defaults.
    #[test]
    fn compose_maps_the_fields_onto_engine_units() {
        TYPE.set(Some(RwSignal::new("number".to_string())));
        FORMAT.set(Some(RwSignal::new("lowerLetter".to_string())));
        LEVEL.set(Some(RwSignal::new("0".to_string())));
        START.set(Some(RwSignal::new("3".to_string())));
        TEXT_INDENT.set(Some(RwSignal::new("1".to_string())));
        ALIGNED_AT.set(Some(RwSignal::new(String::new())));
        ALIGN.set(Some(RwSignal::new("left".to_string())));
        FOLLOW.set(Some(RwSignal::new("tab".to_string())));
        INCLUDE_LEVEL.set(Some(RwSignal::new(false)));
        RESTART.set(Some(RwSignal::new(false)));
        let spec: serde_json::Value = serde_json::from_str(&compose_spec().unwrap()).unwrap();
        assert_eq!(spec["numFmt"], serde_json::json!("lowerLetter"));
        assert_eq!(spec["lvlText"], serde_json::json!("%1."));
        assert_eq!(spec["start"], serde_json::json!(3));
        assert_eq!(spec["indent"], serde_json::json!(567), "1 cm = 567 twips (the shell's ONE conversion)");
        assert_eq!(spec["at"], serde_json::Value::Null, "an empty Aligned at stays the engine's default gutter");
        assert_eq!(spec["restart"], serde_json::json!(false));

        // A bullet glyph maps to numFmt bullet with the glyph as the mask.
        FORMAT.set(Some(RwSignal::new("bullet\u{25E6}".to_string())));
        TYPE.set(Some(RwSignal::new("bullet".to_string())));
        let spec: serde_json::Value = serde_json::from_str(&compose_spec().unwrap()).unwrap();
        assert_eq!(spec["numFmt"], serde_json::json!("bullet"));
        assert_eq!(spec["lvlText"], serde_json::json!("\u{25E6}"));
    }

    #[test]
    fn bad_values_are_refused_not_faked() {
        TYPE.set(Some(RwSignal::new("number".to_string())));
        FORMAT.set(Some(RwSignal::new("romanNumerals".to_string())));
        LEVEL.set(Some(RwSignal::new("0".to_string())));
        START.set(Some(RwSignal::new("1".to_string())));
        TEXT_INDENT.set(Some(RwSignal::new(String::new())));
        ALIGNED_AT.set(Some(RwSignal::new(String::new())));
        ALIGN.set(Some(RwSignal::new("left".to_string())));
        FOLLOW.set(Some(RwSignal::new("tab".to_string())));
        INCLUDE_LEVEL.set(Some(RwSignal::new(false)));
        RESTART.set(Some(RwSignal::new(false)));
        assert!(compose_spec().is_err(), "an unknown format family cannot apply");
        START.set(Some(RwSignal::new("abc".to_string())));
        FORMAT.set(Some(RwSignal::new("decimal".to_string())));
        assert!(compose_spec().is_err(), "a non-numeric start cannot apply");
    }

    #[test]
    fn the_preview_spells_the_marker() {
        TYPE.set(Some(RwSignal::new("number".to_string())));
        START.set(Some(RwSignal::new("3".to_string())));
        FORMAT.set(Some(RwSignal::new("lowerLetter".to_string())));
        assert_eq!(preview_text(), "c.  Sample text");
        FORMAT.set(Some(RwSignal::new("upperRoman".to_string())));
        assert_eq!(preview_text(), "III.  Sample text");
        FORMAT.set(Some(RwSignal::new("decimal".to_string())));
        assert_eq!(preview_text(), "3.  Sample text");
        TYPE.set(Some(RwSignal::new("bullet".to_string())));
        FORMAT.set(Some(RwSignal::new("bullet\u{25E6}".to_string())));
        assert_eq!(preview_text(), "\u{25E6}  Sample text");
    }
}

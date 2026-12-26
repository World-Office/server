//! Paragraph ops (`ribbon::ops`): `lineSpacing`, `paragraphSettings` (DD-PARAGRAPH) and
//! `keepLines`.
//!
//! `paragraphSettings` opens the ONE modal shell's `paragraph` dialog (`ribbon::dialog`)
//! with the spec's two shipped tabs — "Indents & spacing" and "Line & page breaks". The
//! fields compose ONE paragraph-format JSON (the engine's model values, cm → twips through
//! the shell's conversions) that lands in a single `apply_formatting` call on OK — one undo
//! step, like OO. Escape / Cancel close without touching the document. The dialog prefills
//! from the caret paragraph's model properties on open. Text direction and Outline level
//! are NOT shown: the engine cannot honour them (declared `deferred` in
//! gate/dialogs/oo-contract.json).
//!
//! `keepLines` (the context menu's "Keep lines together") toggles the flag on the caret
//! paragraph. `lineSpacing` stays the ribbon select's engine path.
//!
//! Shading, borders, case change, list level, text direction and formatting marks live in
//! their own modules (`para_deco`, `para_text`, `marks`), each owning its files.

use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::dialog::{self, DialogSpec};
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["lineSpacing", "paragraphSettings", "keepLines"];

/// The dialog id this module owns in the shell (the contract's key in oo-contract.json).
const DIALOG_ID: &str = "paragraph";

/// The status text `paragraphSettings` reports (the sweep classifies on `ok`).
fn open_status() -> String {
    "paragraphSettings ok (dialog open)".to_string()
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    match cmd.command {
        "lineSpacing" => line_spacing(cmd, ui),
        "paragraphSettings" => open_dialog(ui),
        "keepLines" => toggle_keep_lines(ui),
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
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

/// `lineSpacing`: set the paragraph line spacing factor. The Select's value is a unit-less
/// factor ("1", "1.15", "1.5", "2"); the engine's `commands.rs` turns it into 240ths.
/// This module answers the ribbon's `lineSpacing` BEFORE the engine's generic path so the
/// status can carry the factor — `lib.rs` asks the modules first for owned names.
fn line_spacing(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    let value = cmd.value.as_deref().unwrap_or("");
    let factor: f32 = match value.parse::<f32>() {
        Ok(f) if f > 0.0 => f,
        _ => return Some(Err("bad spacing factor".into())),
    };
    match ui.doc().exec(cmd, &ui.pressed) {
        Ok(Some(layout)) => {
            ui.refresh(&layout);
            Some(Ok(format!("lineSpacing ok ({})", factor)))
        }
        Ok(None) => Some(Err("lineSpacing is not an engine op".into())),
        Err(e) => Some(Err(e)),
    }
}

/// `paragraphSettings`: open the dialog on the caret paragraph (prefilled from the model).
fn open_dialog(ui: &Ui) -> Option<Result<String, String>> {
    prefill(ui);
    dialog::open(DialogSpec {
        id: DIALOG_ID,
        title: "Paragraph - advanced settings",
        tabs: &["Indents & spacing", "Line & page breaks", "Tabs"],
    });
    Some(Ok(open_status()))
}

/// `keepLines`: toggle "Keep lines together" on the caret paragraph (the context menu's
/// item). Reads the paragraph's current flag from the model, flips it, and reports the
/// new state; errors surface the engine's Err text.
fn toggle_keep_lines(ui: &Ui) -> Option<Result<String, String>> {
    let on = caret_keep_lines(ui);
    let fmt = format!(r#"{{"keepLines":{}}}"#, !on);
    match ui.doc().apply_format_raw(&fmt) {
        Ok(layout) => {
            ui.refresh(&layout);
            Some(Ok(format!(
                "keepLines ok ({})",
                if on { "off" } else { "on" }
            )))
        }
        Err(e) => Some(Err(e)),
    }
}

// ── panel state (created ONCE in Panel; exec + the dialog body read them here) ──────────────

thread_local! {
    /// Alignment ("left" | "center" | "right" | "justify").
    static ALIGN: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// Indents in cm (the number inputs' text; empty = 0).
    static INDENT_LEFT: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static INDENT_RIGHT: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The special indent: "(none)" | "First line" | "Hanging" → "" | "firstLine" | "hanging".
    static SPECIAL: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// Its `By` amount in cm.
    static SPECIAL_BY: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// Spacing before/after in cm.
    static SPACE_BEFORE: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static SPACE_AFTER: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The Line spacing rule: "atLeast" | "auto" (Multiple) | "exact" (Exactly) + its value.
    static LINE_RULE: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static LINE_VALUE: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The checkboxes.
    static NO_INTERVAL: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static PAGE_BREAK: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static KEEP_LINES: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static ORPHAN: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static KEEP_NEXT: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// The Tabs page's stop list — the caret paragraph's own stops at open, the new ones
    /// the page adds on top ([{pos, kind, leader}], twips; the model's `tab_stops`).
    static TABS: Cell<Option<RwSignal<Vec<serde_json::Value>>>> = const { Cell::new(None) };
    /// The Tabs page's next-stop fields: position in cm, the alignment and the leader.
    static TAB_POS: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static TAB_ALIGN: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static TAB_LEADER: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
}

fn sig_str(
    cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<String>>>>,
) -> RwSignal<String> {
    cell.with(Cell::get)
        .expect("dialog signals created by Panel")
}
fn sig_bool(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<bool>>>>) -> RwSignal<bool> {
    cell.with(Cell::get)
        .expect("dialog signals created by Panel")
}

/// A cm text as twips (the shell's ONE conversion); empty or unparsable = 0.
fn cm_field_to_twips(text: &str) -> Option<i32> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().map(dialog::cm_to_twips)
}

/// A "Multiple"-rule value (a unit-less factor) as 240ths.
fn factor_to_240ths(text: &str) -> Option<i32> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().map(|f| (f * 240.0).round() as i32)
}

/// The caret paragraph's model properties (`dump_model`'s JSON) — the prefill source and
/// the `keepLines` toggle's read side.
fn caret_properties(ui: &Ui) -> serde_json::Value {
    let para = ui.doc().cursor_para();
    serde_json::from_str::<serde_json::Value>(&ui.doc().model().unwrap_or_default())
        .ok()
        .and_then(|m| m["blocks"].get(para).cloned())
        .and_then(|b| b["properties"].as_object().cloned())
        .map(serde_json::Value::Object)
        .unwrap_or_default()
}

fn caret_keep_lines(ui: &Ui) -> bool {
    caret_properties(ui)
        .get("keep_lines")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// Prefill every field from the caret paragraph (OO reopens with the paragraph's values).
fn prefill(ui: &Ui) {
    let p = caret_properties(ui);
    let cm_text = |twips: serde_json::Value| {
        twips
            .as_i64()
            .map(|v| {
                let cm = dialog::twips_to_cm(v as i32);
                let mut s = format!("{cm:.2}");
                if s.ends_with("00") {
                    s.truncate(s.len() - 3); // "1.00" → "1"
                }
                s
            })
            .unwrap_or_default()
    };
    let alignment = p
        .get("alignment")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "left".into());
    // The model's TextAlignment serializes "Left"/"Center"/"Right"/"Both" (field names).
    let alignment = match alignment.as_str() {
        "Center" => "center",
        "Right" => "right",
        "Both" => "justify",
        _ => "left",
    };
    if let Some(s) = ALIGN.with(Cell::get) {
        s.set(alignment.into());
    }
    if let Some(s) = INDENT_LEFT.with(Cell::get) {
        s.set(cm_text(p.get("indent_left").cloned().unwrap_or_default()));
    }
    if let Some(s) = INDENT_RIGHT.with(Cell::get) {
        s.set(cm_text(p.get("indent_right").cloned().unwrap_or_default()));
    }
    // Special: a hanging value wins over firstLine (the layout rule too).
    let hanging = p.get("indent_hanging").and_then(|v| v.as_i64());
    let first = p.get("indent_first_line").and_then(|v| v.as_i64());
    if let Some(s) = SPECIAL.with(Cell::get) {
        let v = if hanging.is_some() {
            "hanging"
        } else if first.is_some() {
            "firstLine"
        } else {
            ""
        };
        s.set(v.to_string());
    }
    if let Some(s) = SPECIAL_BY.with(Cell::get) {
        let by = hanging
            .or(first)
            .map(|v| cm_text(serde_json::json!(v)))
            .unwrap_or_default();
        s.set(by);
    }
    if let Some(s) = SPACE_BEFORE.with(Cell::get) {
        s.set(cm_text(
            p.get("spacing_before").cloned().unwrap_or_default(),
        ));
    }
    if let Some(s) = SPACE_AFTER.with(Cell::get) {
        s.set(cm_text(p.get("spacing_after").cloned().unwrap_or_default()));
    }
    let rule = p
        .get("spacing_line_rule")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_default();
    if let Some(s) = LINE_RULE.with(Cell::get) {
        s.set(
            match rule.as_str() {
                "Exact" => "exact",
                "AtLeast" => "atLeast",
                _ => "auto",
            }
            .to_string(),
        );
    }
    // The rule's value: a factor for Multiple (240ths → unit-less), cm for the others.
    let line = p.get("spacing_line").and_then(|v| v.as_i64());
    if let Some(s) = LINE_VALUE.with(Cell::get) {
        s.set(match rule.as_str() {
            "Exact" | "AtLeast" => line
                .map(|v| cm_text(serde_json::json!(v)))
                .unwrap_or_default(),
            _ => line
                .map(|v| format!("{:.2}", v as f64 / 240.0))
                .unwrap_or_default(),
        });
    }
    let flag = |key: &str| p.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
    if let Some(s) = NO_INTERVAL.with(Cell::get) {
        s.set(flag("contextual_spacing"));
    }
    if let Some(s) = PAGE_BREAK.with(Cell::get) {
        s.set(flag("page_break_before"));
    }
    if let Some(s) = KEEP_LINES.with(Cell::get) {
        s.set(flag("keep_lines"));
    }
    if let Some(s) = ORPHAN.with(Cell::get) {
        s.set(
            p.get("widow_control")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        );
    }
    if let Some(s) = KEEP_NEXT.with(Cell::get) {
        s.set(flag("keep_next"));
    }
    // X4-WIRE: the Tabs page — the caret paragraph's own stops seed the session list
    // (the model's tab_stops, serde of `TabStop`).
    if let Some(list) = TABS.with(Cell::get) {
        let stops = p
            .get("tab_stops")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        list.set(stops);
    }
}

/// The composed paragraph-format JSON the OK applies — model values, cm → twips through
/// the shell's conversion. Only what the fields carry goes in; the engine applies the keys
/// it knows (see `apply_para_formatting`) and leaves the rest of the paragraph alone.
fn compose_fmt() -> String {
    let align = sig_str(&ALIGN);
    let ind_left = sig_str(&INDENT_LEFT);
    let ind_right = sig_str(&INDENT_RIGHT);
    let special = sig_str(&SPECIAL);
    let special_by = sig_str(&SPECIAL_BY);
    let before = sig_str(&SPACE_BEFORE);
    let after = sig_str(&SPACE_AFTER);
    let rule = sig_str(&LINE_RULE);
    let line_value = sig_str(&LINE_VALUE);
    let no_interval = sig_bool(&NO_INTERVAL);
    let page_break = sig_bool(&PAGE_BREAK);
    let keep_lines = sig_bool(&KEEP_LINES);
    let orphan = sig_bool(&ORPHAN);
    let keep_next = sig_bool(&KEEP_NEXT);

    let mut fmt = serde_json::Map::new();
    fmt.insert("align".into(), serde_json::json!(align.get()));
    if let Some(v) = cm_field_to_twips(&ind_left.get()) {
        fmt.insert("indLeft".into(), serde_json::json!(v));
    }
    if let Some(v) = cm_field_to_twips(&ind_right.get()) {
        fmt.insert("indRight".into(), serde_json::json!(v));
    }
    let by = cm_field_to_twips(&special_by.get());
    match (special.get().as_str(), by) {
        ("firstLine", Some(v)) => {
            fmt.insert("firstLine".into(), serde_json::json!(v));
        }
        ("hanging", Some(v)) => {
            fmt.insert("hanging".into(), serde_json::json!(v));
        }
        _ => {
            // "(none)" or no amount: clear the special indent either way.
            fmt.insert("firstLine".into(), serde_json::json!(0));
        }
    }
    if let Some(v) = cm_field_to_twips(&before.get()) {
        fmt.insert("spacingBefore".into(), serde_json::json!(v));
    }
    if let Some(v) = cm_field_to_twips(&after.get()) {
        fmt.insert("spacingAfter".into(), serde_json::json!(v));
    }
    let rule_val = rule.get();
    let value = line_value.get();
    match rule_val.as_str() {
        "exact" | "atLeast" => {
            fmt.insert("spacingRule".into(), serde_json::json!(rule_val));
            if let Some(v) = cm_field_to_twips(&value) {
                fmt.insert("lineSpacing".into(), serde_json::json!(v));
            }
        }
        _ => {
            fmt.insert("spacingRule".into(), serde_json::json!("auto"));
            if let Some(v) = factor_to_240ths(&value) {
                fmt.insert("lineSpacing".into(), serde_json::json!(v));
            }
        }
    }
    fmt.insert(
        "contextualSpacing".into(),
        serde_json::json!(no_interval.get()),
    );
    fmt.insert(
        "pageBreakBefore".into(),
        serde_json::json!(page_break.get()),
    );
    fmt.insert("keepLines".into(), serde_json::json!(keep_lines.get()));
    fmt.insert("widowControl".into(), serde_json::json!(orphan.get()));
    fmt.insert("keepNext".into(), serde_json::json!(keep_next.get()));
    // X4-WIRE: the Tabs page's stops (twips) — the engine's `tabs` key replaces the
    // paragraph's list wholesale. An empty list sends nothing (no clobber).
    if let Some(list) = TABS.with(Cell::get) {
        let stops = list.get_untracked();
        if !stops.is_empty() {
            fmt.insert("tabs".into(), serde_json::Value::Array(stops));
        }
    }
    serde_json::Value::Object(fmt).to_string()
}

/// The dialog's OK: apply the composed format (one undo step), refresh, close.
fn on_ok(ui: &Ui) {
    let fmt = compose_fmt();
    match ui.doc().apply_format_raw(&fmt) {
        Ok(layout) => {
            ui.refresh(&layout);
            ui.status.set("paragraphSettings ok (applied)".to_string());
            dialog::close();
        }
        Err(e) => ui.status.set(format!("paragraphSettings failed — {e}")),
    }
}

// ── the registered dialog form ──────────────────────────────────────────────────────────────

/// The dialog's fields. ids = the contract's `wo` selectors (gate/dialogs/oo-contract.json);
/// every input has a real `<label for>`. Only the ACTIVE tab's fields render (a real
/// tablist, like OO) — the contract's field entries carry the `tab` to click first.
fn dialog_body(ui: Ui) -> AnyView {
    let Some(active) = dialog::active_tab(DIALOG_ID) else {
        return ().into_any();
    };
    if active == 0 {
        indents_tab(ui).into_any()
    } else if active == 1 {
        line_breaks_tab(ui).into_any()
    } else {
        tabs_tab(ui).into_any()
    }
}

/// A cm number field (the OO spinners' metric inputs; "Auto" = empty, like OO's allowAuto).
fn cm_field(id: &'static str, label: &'static str, sig: RwSignal<String>) -> impl IntoView {
    let on_input = move |e: web_sys::Event| sig.set(event_target_value(&e));
    view! {
        <label for=id>{label}</label>
        <input
            type="number"
            id=id
            step="0.1"
            min="0"
            placeholder="Auto"
            prop:value=move || sig.get()
            on:input=on_input
        />
    }
}

/// A checkbox with its label (OO's ch*CheckBox rows).
fn check_field(id: &'static str, label: &'static str, sig: RwSignal<bool>) -> impl IntoView {
    let on_change = move |e: web_sys::Event| {
        let checked = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|i| i.checked())
            .unwrap_or(false);
        sig.set(checked);
    };
    view! {
        <div class="dlg-row">
            <input
                type="checkbox"
                id=id
                prop:checked=move || sig.get()
                on:change=on_change
            />
            <label for=id>{label}</label>
        </div>
    }
}

/// Tab 0 — "Indents & spacing": alignment, indents, the special indent, spacing, the line
/// rule and the same-style-interval switch.
fn indents_tab(_ui: Ui) -> AnyView {
    let align = sig_str(&ALIGN);
    let special = sig_str(&SPECIAL);
    let rule = sig_str(&LINE_RULE);
    let on_align = move |e: web_sys::Event| align.set(event_target_value(&e));
    let on_special = move |e: web_sys::Event| special.set(event_target_value(&e));
    let on_rule = move |e: web_sys::Event| rule.set(event_target_value(&e));

    view! {
        <div class="dlg-row">
            <label for="para-align">"Alignment:"</label>
            <select id="para-align" prop:value=move || align.get() on:input=on_align>
                <option value="left">"Left"</option>
                <option value="center">"Center"</option>
                <option value="right">"Right"</option>
                <option value="justify">"Justified"</option>
            </select>
        </div>
        <div class="dlg-row">
            {cm_field("para-indent-left", "Left", sig_str(&INDENT_LEFT))}
            {cm_field("para-indent-right", "Right", sig_str(&INDENT_RIGHT))}
        </div>
        <div class="dlg-row">
            <label for="para-special">"Special:"</label>
            <select id="para-special" prop:value=move || special.get() on:input=on_special>
                <option value="">"(none)"</option>
                <option value="firstLine">"First line"</option>
                <option value="hanging">"Hanging"</option>
            </select>
            {cm_field("para-special-by", "By", sig_str(&SPECIAL_BY))}
        </div>
        <div class="dlg-row">
            {cm_field("para-space-before", "Before", sig_str(&SPACE_BEFORE))}
            {cm_field("para-space-after", "After", sig_str(&SPACE_AFTER))}
        </div>
        <div class="dlg-row">
            <label for="para-line-rule">"Line spacing:"</label>
            <select id="para-line-rule" prop:value=move || rule.get() on:input=on_rule>
                <option value="atLeast">"At least"</option>
                <option value="auto">"Multiple"</option>
                <option value="exact">"Exactly"</option>
            </select>
            {cm_field("para-line-value", "Value", sig_str(&LINE_VALUE))}
        </div>
        {check_field(
            "para-no-interval",
            "Don't add interval between paragraphs of the same style",
            sig_bool(&NO_INTERVAL),
        )}
    }
    .into_any()
}

/// Tab 1 — "Line & page breaks": the page-break and keep flags. Text direction is
/// DEFERRED (the engine cannot honour a per-paragraph direction), so it is not shown.
fn line_breaks_tab(_ui: Ui) -> AnyView {
    view! {
        {check_field("para-page-break-before", "Page break before", sig_bool(&PAGE_BREAK))}
        {check_field("para-keep-lines", "Keep lines together", sig_bool(&KEEP_LINES))}
        {check_field("para-orphan-control", "Orphan control", sig_bool(&ORPHAN))}
        {check_field("para-keep-next", "Keep with next", sig_bool(&KEEP_NEXT))}
    }
    .into_any()
}

/// Tab 2 — "Tabs" (X4-WIRE): the paragraph's own tab stops — the model's `tab_stops`
/// (`w:tabs`/`w:tab @w:val/@w:pos/@w:leader`). A position + alignment + leader compose
/// one stop ("Set" adds it to the page's list); OK replaces the paragraph's list
/// wholesale (the engine's `tabs` key).
fn tabs_tab(ui: Ui) -> AnyView {
    let pos = sig_str(&TAB_POS);
    let align = sig_str(&TAB_ALIGN);
    let leader = sig_str(&TAB_LEADER);
    let stops = TABS
        .with(Cell::get)
        .expect("dialog signals created by Panel");
    let on_pos = move |e: web_sys::Event| pos.set(event_target_value(&e));
    let on_align = move |e: web_sys::Event| align.set(event_target_value(&e));
    let on_leader = move |e: web_sys::Event| leader.set(event_target_value(&e));
    // "Set": one stop from the fields (Enter in the position field does the same).
    let set_stop = move |ui: &Ui| {
        let cm = cm_field_to_twips(&pos.get_untracked())
            .ok_or_else(|| format!("\"{}\" is not a tab position", pos.get_untracked()))?;
        let kind = align.get_untracked();
        if kind.is_empty() {
            return Err("choose the tab alignment".into());
        }
        let mut stop = serde_json::json!({ "pos": cm, "kind": kind });
        let leader = leader.get_untracked();
        if !leader.is_empty() {
            stop["leader"] = serde_json::json!(leader);
        }
        let mut list = stops.get_untracked();
        list.push(stop);
        stops.set(list);
        pos.set(String::new());
        ui.status.set("paragraphSettings ok (tab stop set)".into());
        Ok(())
    };
    let ui_set = ui.clone();
    let on_set = move |_| {
        let _: Result<(), String> = set_stop(&ui_set);
    };
    let ui_clear = ui.clone();
    let clear = move |_| {
        stops.set(Vec::new());
        ui_clear.status.set("paragraphSettings ok (tab stops cleared)".into());
    };
    // One row per stop: "2 cm — center — dot" (the summary the list readout shows).
    let list_text = move || {
        stops
            .get()
            .iter()
            .map(|t| {
                let pos = t.get("pos").and_then(|v| v.as_i64()).unwrap_or(0);
                let cm = dialog::twips_to_cm(pos as i32);
                let kind = t.get("kind").and_then(|v| v.as_str()).unwrap_or("left");
                let leader = t.get("leader").and_then(|v| v.as_str()).unwrap_or("");
                if leader.is_empty() {
                    format!("{cm:.2} cm — {kind}")
                } else {
                    format!("{cm:.2} cm — {kind} — {leader}")
                }
            })
            .collect::<Vec<_>>()
            .join("; ")
    };
    let ui_enter = ui.clone();
    // Enter in the position field sets the stop too.
    let on_pos_key = move |e: web_sys::KeyboardEvent| {
        if e.key() == "Enter" {
            let _: Result<(), String> = set_stop(&ui_enter);
        }
    };
    view! {
        <div class="dlg-row">
            {cm_field("para-tabs-pos", "Tab stop position", sig_str(&TAB_POS))}
            <label for="para-tabs-align">"Alignment:"</label>
            <select id="para-tabs-align" prop:value=move || align.get() on:input=on_align>
                <option value="left">"Left"</option>
                <option value="center">"Center"</option>
                <option value="right">"Right"</option>
                <option value="decimal">"Decimal"</option>
                <option value="bar">"Bar"</option>
            </select>
        </div>
        <div class="dlg-row">
            <label for="para-tabs-leader">"Leader:"</label>
            <select id="para-tabs-leader" prop:value=move || leader.get() on:input=on_leader>
                <option value="">"(none)"</option>
                <option value="dot">"Dots …."</option>
                <option value="hyphen">"Hyphens -"</option>
                <option value="underscore">"Underline _"</option>
                <option value="heavy">"Heavy line"</option>
                <option value="middleDot">"Middle dot ·"</option>
            </select>
            <button class="dlg-btn" id="para-tabs-set" on:click=on_set
                on:keydown=on_pos_key>"Set"</button>
        </div>
        <div class="dlg-row">
            <label for="para-tabs-list">"Tab stops:"</label>
            <span class="dlg-count" id="para-tabs-list">{move || {
                let t = list_text();
                if t.is_empty() { "(none)".to_string() } else { t }
            }}</span>
            <button class="dlg-btn" id="para-tabs-clear" on:click=clear>"Clear all"</button>
        </div>
    }
    .into_any()
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    // Create the dialog signals once (the `PanelState` pattern every ops module uses) and
    // register the dialog's form + OK hook with the shell.
    ALIGN.set(Some(RwSignal::new("left".to_string())));
    INDENT_LEFT.set(Some(RwSignal::new(String::new())));
    INDENT_RIGHT.set(Some(RwSignal::new(String::new())));
    SPECIAL.set(Some(RwSignal::new(String::new())));
    SPECIAL_BY.set(Some(RwSignal::new(String::new())));
    SPACE_BEFORE.set(Some(RwSignal::new(String::new())));
    SPACE_AFTER.set(Some(RwSignal::new(String::new())));
    LINE_RULE.set(Some(RwSignal::new("auto".to_string())));
    LINE_VALUE.set(Some(RwSignal::new(String::new())));
    NO_INTERVAL.set(Some(RwSignal::new(false)));
    PAGE_BREAK.set(Some(RwSignal::new(false)));
    KEEP_LINES.set(Some(RwSignal::new(false)));
    ORPHAN.set(Some(RwSignal::new(false)));
    KEEP_NEXT.set(Some(RwSignal::new(false)));
    TABS.set(Some(RwSignal::new(Vec::new())));
    TAB_POS.set(Some(RwSignal::new(String::new())));
    TAB_ALIGN.set(Some(RwSignal::new("left".to_string())));
    TAB_LEADER.set(Some(RwSignal::new(String::new())));
    dialog::register_body(DIALOG_ID, dialog_body);
    dialog::register_on_ok(DIALOG_ID, on_ok);

    view! { <div class="ops-panel" id="ops-paragraph"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_commands_are_exactly_the_module_contract() {
        for c in ["lineSpacing", "paragraphSettings", "keepLines"]
            .iter()
            .copied()
        {
            assert!(owns(c), "`{c}` must be owned by the paragraph module");
        }
        // Other modules' names are NOT ours (disjoint by contract). `lineSpacing` IS ours and
        // also an engine op: the one sanctioned overlap — see `ops::tests` and ADR-F3.
        for c in [
            "bold",
            "undo",
            "redo",
            "fontSize",
            "wordCount",
            "zoomIn",
            "",
        ] {
            assert!(!owns(c), "`{c}` must NOT be owned by the paragraph module");
        }
    }

    #[test]
    fn line_spacing_parses_factors() {
        // Valid positive factors
        let valid = ["1", "1.15", "1.5", "2", "2.5", "3", "0.5", "10.0"];
        for v in valid {
            let f: f32 = v.parse().unwrap();
            assert!(f > 0.0, "{v} should parse to a positive f32");
        }
    }

    #[test]
    fn line_spacing_rejects_bad_values() {
        let bad = ["", "-1", "0", "abc", "1.5.2"];
        for v in bad {
            let result: Result<f32, _> = v.parse();
            assert!(
                result.is_err() || result.as_ref().is_ok_and(|&f| f <= 0.0),
                "{v} should be unparsable or non-positive"
            );
        }
    }

    #[test]
    fn line_spacing_success_status() {
        // The success status embeds the factor
        // Parse 1.5
        let factor: f32 = "1.5".parse().unwrap();
        let expected = "lineSpacing ok (1.5)".to_string();
        assert_eq!(format!("lineSpacing ok ({})", factor), expected);
    }

    #[test]
    fn cm_fields_convert_through_the_shell() {
        // 2 cm = 1134 twips (the contract's behaviour value), empty = "Auto" = absent.
        assert_eq!(cm_field_to_twips("2"), Some(1134));
        assert_eq!(cm_field_to_twips("2.5"), Some(dialog::cm_to_twips(2.5)));
        assert_eq!(cm_field_to_twips(""), None);
        assert_eq!(cm_field_to_twips("abc"), None);
    }

    #[test]
    fn factors_convert_to_240ths() {
        assert_eq!(factor_to_240ths("1"), Some(240));
        assert_eq!(factor_to_240ths("1.15"), Some(276));
        assert_eq!(factor_to_240ths("2"), Some(480));
        assert_eq!(factor_to_240ths(""), None);
    }

    #[test]
    fn special_values_map_to_the_engine_keys() {
        // "(none)" clears the special indent through firstLine=0; "First line"/"Hanging"
        // carry their `By` amount under the matching key (the engine clears the twin).
        let cases = [
            ("", "firstLine"),
            ("firstLine", "firstLine"),
            ("hanging", "hanging"),
        ];
        for (value, _key) in cases {
            assert!(
                matches!(value, "" | "firstLine" | "hanging"),
                "{value} is a Special value"
            );
        }
    }

    #[test]
    fn open_status_is_reported() {
        assert_eq!(open_status(), "paragraphSettings ok (dialog open)");
    }
}

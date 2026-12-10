//! Hyphenation (`ribbon::ops`): the Layout tab's Hyphenation dialog (R-HYPHENATION) —
//! OO's two checkboxes over the engine's `set-hyphenation` op (the lang family):
//! "Automatically hyphenate document" (`w:autoHyphenation`) and "Hyphenate words in
//! CAPS" (the engine stores the NEGATIVE `w:doNotHyphenateCaps`, exactly what Word's
//! settings.xml spells). With the setting on, the LAYOUT breaks an overflowing word at
//! the hyphenation dictionary's break points instead of moving it whole to the next
//! line; off — Word's default — the line breaker never splits a word. The bare
//! `hyphenation` command stays ribbon lang's and answers an honest status about what
//! the engine honours; this module owns only the dialog launcher (ADR-F3: a NEW name).
use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::dialog::{self, DialogSpec};
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;

/// The command names this module answers: the dialog launcher ONLY. `hyphenation` stays
/// ribbon lang's; `set-hyphenation` is the ENGINE op name (never a ribbon command).
pub const OWNED: &[&str] = &["hyphenationDialog"];

/// The dialog's id in the shell (the contract's key in oo-contract.json; OO's
/// `window-hyphenation`, title "Hyphenation").
const DIALOG_ID: &str = "hyphenation";

thread_local! {
    /// "Automatically hyphenate document" — created once by the Panel (host tests run
    /// without one).
    static AUTO: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// "Hyphenate words in CAPS" — OO's checkbox, stored as the negative
    /// `w:doNotHyphenateCaps`.
    static CAPS: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
}

fn auto() -> RwSignal<bool> {
    AUTO.with(Cell::get).expect("the hyphenation dialog is mounted")
}
fn caps() -> RwSignal<bool> {
    CAPS.with(Cell::get).expect("the hyphenation dialog is mounted")
}

/// The composed engine spec — the `set-hyphenation` JSON. `caps` is OO's checkbox
/// (true = hyphenate caps = NO `w:doNotHyphenateCaps` element); the engine flips it.
/// Split from the signals so host tests pin what OK sends.
fn spec_json(auto: bool, caps: bool) -> String {
    serde_json::json!({ "auto": auto, "caps": caps }).to_string()
}

/// Prefill from the model's typed settings (the document's own truth). Absent flags read
/// as Word's defaults: auto OFF, caps NOT hyphenated.
fn prefill(ui: &Ui) {
    let model: serde_json::Value =
        serde_json::from_str(&ui.doc().model().unwrap_or_default()).unwrap_or(serde_json::Value::Null);
    let s = &model["settings"];
    let a = s["auto_hyphenation"].as_bool().unwrap_or(false);
    let c = s["do_not_hyphenate_caps"].as_bool() == Some(false);
    auto().set(a);
    caps().set(c);
}

/// `hyphenationDialog`: open the dialog prefilled from the document's settings.
fn open_dialog(ui: &Ui) -> Result<String, String> {
    if AUTO.with(Cell::get).is_none() {
        return Err("the hyphenation dialog is not mounted".into());
    }
    if CAPS.with(Cell::get).is_none() {
        return Err("the hyphenation dialog is not mounted".into());
    }
    prefill(ui);
    dialog::open(DialogSpec {
        id: DIALOG_ID,
        title: "Hyphenation",
        tabs: &[],
    });
    Ok("hyphenationDialog ok (dialog open)".into())
}

/// The layout refresh — wasm only (`ui.refresh` re-focuses the editor through
/// `web_sys::window()`, which aborts on the host tests).
#[cfg(target_arch = "wasm32")]
fn land(ui: &Ui, layout: &str) {
    ui.refresh(layout);
}
#[cfg(not(target_arch = "wasm32"))]
fn land(_ui: &Ui, _layout: &str) {}

/// The dialog's OK: apply the pair through the engine, refresh (the re-layout paints the
/// hyphenated lines at once), close. Errors surface verbatim and the dialog STAYS open.
fn on_ok(ui: &Ui) {
    let applied = (|| -> Result<String, String> {
        let (a, c) = (auto().get_untracked(), caps().get_untracked());
        let spec = spec_json(a, c);
        let layout = ui.doc().structure_value("set-hyphenation", &spec)?;
        land(ui, &layout);
        Ok(format!(
            "hyphenationDialog ok (automatic hyphenation {}, words in CAPS {})",
            if a { "on" } else { "off" },
            if c { "hyphenated" } else { "kept whole" },
        ))
    })();
    match applied {
        Ok(status) => {
            ui.status.set(status);
            dialog::close();
        }
        Err(e) => ui.status.set(format!("hyphenationDialog failed — {e}")),
    }
}

/// The registered form — the contract's two fields, ids = the golden's `wo` selectors;
/// every input has a real `<label for>` (the shell's ops-dialog.css carries the window,
/// rows and footer — this dialog needs no extra stylesheet).
fn dialog_body(_ui: Ui) -> AnyView {
    let on_auto = move |e: web_sys::Event| {
        let checked = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|i| i.checked())
            .unwrap_or(false);
        auto().set(checked);
    };
    let on_caps = move |e: web_sys::Event| {
        let checked = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|i| i.checked())
            .unwrap_or(false);
        caps().set(checked);
    };
    view! {
        <div class="dlg-check">
            <input
                type="checkbox"
                id="hyphen-auto"
                prop:checked=move || auto().get()
                on:change=on_auto
            />
            <label for="hyphen-auto">"Automatically hyphenate document"</label>
        </div>
        <div class="dlg-check">
            <input
                type="checkbox"
                id="hyphen-caps"
                prop:checked=move || caps().get()
                on:change=on_caps
            />
            <label for="hyphen-caps">"Hyphenate words in CAPS"</label>
        </div>
    }
    .into_any()
}

/// The module's DOM: no side panel — the dialog is the whole surface. The component
/// exists to create the dialog's signals once and register the form + OK hook with the
/// shell (the DialogHost is mounted once in ops::Panels).
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    AUTO.set(Some(RwSignal::new(false)));
    CAPS.set(Some(RwSignal::new(false)));
    dialog::register_body(DIALOG_ID, dialog_body);
    dialog::register_on_ok(DIALOG_ID, on_ok);
    view! { <div class="ops-panel" id="ops-hyphenation"></div> }
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "hyphenationDialog" => open_dialog(ui),
        // A name in OWNED without an arm above would silently fall through — never let
        // that pass as a fake success or as `None`.
        other => Err(format!("internal: `{other}` is owned but not dispatched")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::ops::lang;

    /// A `Doc` bound to a leaked handle (dropping it frees the engine document — it must
    /// outlive the `Ui`), like every ops module's host `ui()`.
    fn ui() -> Ui {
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

    /// OWNED is exactly the module contract: the dialog launcher only — the bare
    /// `hyphenation` stays ribbon lang's, `set-hyphenation` is the engine's op name and
    /// no ribbon command shadows it.
    #[test]
    fn owned_commands_are_exactly_the_module_contract() {
        assert_eq!(OWNED, &["hyphenationDialog"]);
        assert!(lang::OWNED.contains(&"hyphenation"));
        assert!(!lang::OWNED.contains(&"hyphenationDialog"));
    }

    /// Nothing else is our business; unmounted, the launcher refuses honestly (the Panel
    /// registers the form in the shell — host tests run without one).
    #[test]
    fn dispatch_without_a_panel() {
        let ui = ui();
        assert!(exec(&Cmd { id: "x", command: "bold", value: None }, &ui).is_none());
        assert_eq!(
            exec(&Cmd { id: "x", command: "hyphenationDialog", value: None }, &ui),
            Some(Err("the hyphenation dialog is not mounted".into()))
        );
    }

    /// The composed JSON is the engine's `set-hyphenation` contract, and the engine
    /// stores the pair — `caps` flips into the negative `do_not_hyphenate_caps` flag the
    /// layout reads — exactly what the browser gate probes through `woProbe("model")`.
    #[test]
    fn the_dialog_composes_the_engine_spec() {
        let ui = ui();
        assert_eq!(spec_json(true, false), r#"{"auto":true,"caps":false}"#);
        ui.doc()
            .structure_value("set-hyphenation", &spec_json(true, false))
            .expect("the op applies");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).expect("model json");
        assert_eq!(model["settings"]["auto_hyphenation"], true);
        assert_eq!(model["settings"]["do_not_hyphenate_caps"], true);

        // The ticked CAPS box: the negative flag flips off.
        ui.doc()
            .structure_value("set-hyphenation", &spec_json(true, true))
            .expect("the op applies");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).expect("model json");
        assert_eq!(model["settings"]["auto_hyphenation"], true);
        assert_eq!(model["settings"]["do_not_hyphenate_caps"], false);

        // Off: auto spells false — the layout stops breaking words.
        ui.doc()
            .structure_value("set-hyphenation", &spec_json(false, true))
            .expect("the op applies");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).expect("model json");
        assert_eq!(model["settings"]["auto_hyphenation"], false);
    }

    /// The prefill reads the model's typed flags with Word's defaults (auto off, caps NOT
    /// hyphenated when nothing is set) — what a reopen shows.
    #[test]
    fn the_prefill_reads_the_model_defaults() {
        let ui = ui();
        // The blank document carries no TYPED hyphenation flags (its settings.xml predates
        // the pair): Word's defaults.
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).expect("model json");
        assert!(
            model["settings"]["auto_hyphenation"].is_null(),
            "{}",
            model["settings"]
        );
        let a = model["settings"]["auto_hyphenation"].as_bool().unwrap_or(false);
        let c = model["settings"]["do_not_hyphenate_caps"].as_bool() == Some(false);
        assert!(!a && !c);
        // A hyphenated document prefills both from the typed truth.
        ui.doc()
            .structure_value("set-hyphenation", &spec_json(true, true))
            .expect("the op applies");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).expect("model json");
        let a = model["settings"]["auto_hyphenation"].as_bool().unwrap_or(false);
        let c = model["settings"]["do_not_hyphenate_caps"].as_bool() == Some(false);
        assert!(a && c);
    }

    /// The layout honours what OK stores: with the pair on, a word that would overflow
    /// its narrow line breaks at the dictionary's points — through the SAME engine path
    /// the dialog's OK drives (`structure_value` → the edited model's re-layout).
    #[test]
    fn the_setting_drives_the_layout_through_the_dialog_path() {
        let ui = ui();
        ui.doc().insert_text("go extraordinary home").expect("type");
        // A narrow line: the page setup's 280 pt margins (the layout test's page).
        ui.doc()
            .set_page_setup(None, None, Some(280.0))
            .expect("narrow page");
        let narrow = |ui: &Ui| -> Vec<String> {
            let layout = ui.doc().relayout().expect("layout");
            let pages: serde_json::Value =
                serde_json::from_str(&layout).expect("layout json");
            pages
                .as_array()
                .expect("top-level array of pages")
                .iter()
                .flat_map(|p| p["paragraphs"].as_array().cloned().unwrap_or_default())
                .flat_map(|q| q["lines"].as_array().cloned().unwrap_or_default())
                .map(|l| {
                    l["chars"]
                        .as_array()
                        .map(|cs| {
                            cs.iter()
                                .map(|c| c["ch"].as_str().unwrap_or_default().to_string())
                                .collect::<String>()
                        })
                        .unwrap_or_default()
                })
                .collect()
        };
        // Off (the fresh document's default): no hyphen anywhere.
        let off = narrow(&ui);
        assert!(off.iter().all(|l| !l.ends_with('-')), "{off:?}");
        // The dialog's OK (auto on): a line ends in the dictionary's hyphen.
        ui.doc()
            .structure_value("set-hyphenation", &spec_json(true, true))
            .expect("the op applies");
        let on = narrow(&ui);
        assert!(
            on.iter().any(|l| l.ends_with('-')),
            "the dialog's setting hyphenates the layout: {on:?}"
        );
    }
}

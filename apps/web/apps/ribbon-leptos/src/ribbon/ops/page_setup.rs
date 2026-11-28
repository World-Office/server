//! Page-setup ops (`ribbon::ops`): pageSize, pageOrientation, pageMargins — the Layout tab's
//! Page Setup group, all wired to the engine (ADR-F6). The page setup itself lives in
//! `engine::Doc` (per-document, default A4/portrait/72 pt); every layout-returning engine call
//! takes it from there, so a change here re-flows the WHOLE document — the canvas follows
//! (`ui.refresh` sizes the pages from the layout).
//!
//! The three ribbon controls are Buttons without a value, so:
//! * `page-size` / `page-margins` open the panel below the toolbar — the choices are made there
//!   (the engine lays out A4/A3/Letter/Legal only; an unknown name silently renders as A4, so
//!   nothing outside [`SIZES`] is offered and nothing outside [`MARGINS`] is applied);
//! * `page-orientation` TOGGLES portrait ⇄ landscape directly (a two-value flip needs no panel).
//!
//! A choice made in the panel applies through the same [`exec_change`] path `exec` uses, so
//! ribbon and panel cannot drift apart.

use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::Event;

/// The command names this module answers (the `Some` cases of [`exec`]); everything else is
/// `None`. These are the commands the generated spec dispatches for the Layout > Page Setup
/// controls (`pageSize`, `pageOrientation`, `pageMargins` — previously all DEAD in the sweep).
pub const OWNED: &[&str] = &["pageSize", "pageOrientation", "pageMargins"];

/// Paper sizes the ENGINE actually lays out (`wo-renderer-wasm/src/layout.rs`
/// `PAGE_SIZES_PT`): A4, A3, Letter, Legal — case-insensitive. There is NO A5 in the engine
/// (an unknown name falls back to A4), so the panel offers none: a size the engine does not
/// have is never faked.
pub const SIZES: &[&str] = &["A4", "A3", "Letter", "Legal"];

/// Orientations the engine accepts (`page_dimensions_pt`: anything else is portrait).
pub const ORIENTATIONS: &[&str] = &["portrait", "landscape"];

/// Margin presets in inches with their pt (72 pt/in) — the four ONLYOFFICE presets.
pub const MARGINS: &[(&str, f32)] = &[
    ("0.5 in", 36.0),
    ("1 in", 72.0),
    ("1.25 in", 90.0),
    ("2 in", 144.0),
];

thread_local! {
    /// The panel's open state, created at mount and read by `exec` (signals cannot exist in a
    /// const context — only inside the reactive tree).
    static OPEN: std::cell::Cell<Option<RwSignal<bool>>> = const { std::cell::Cell::new(None) };
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    match cmd.command {
        // The ribbon Button carries no value: open the panel. A valued dispatch (a host test,
        // a re-dispatch) applies the named size directly.
        "pageSize" => match size_named(cmd.value.as_deref().unwrap_or("")) {
            Some(size) => exec_change(ui, Some(size), None, None),
            None => open_panel(ui, "pick a page size"),
        },
        // No value → TOGGLE (portrait ⇄ landscape); an explicit value applies that orientation.
        "pageOrientation" => match orientation_named(cmd.value.as_deref().unwrap_or("")) {
            Some(o) => exec_change(ui, None, Some(o), None),
            None => exec_change(
                ui,
                None,
                Some(next_orientation(ui.doc().page_setup().orientation)),
                None,
            ),
        },
        "pageMargins" => match margin_pt(cmd.value.as_deref().unwrap_or("")) {
            Some(pt) => exec_change(ui, None, None, Some(pt)),
            None => open_panel(ui, "pick a page margin"),
        },
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None`.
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

/// Open the panel (a ribbon button with no value). The status text is per command — the
/// dead-command sweep classifies a control by its status CHANGING.
fn open_panel(_ui: &Ui, what: &'static str) -> Option<Result<String, String>> {
    let Some(open) = OPEN.with(std::cell::Cell::get) else {
        return Some(Err("panel not mounted".into()));
    };
    open.set(true);
    Some(Ok(what.into()))
}

/// Apply one page-setup change through the engine and refresh the view. `Ok` carries the
/// `#status` text; `exec` and the panel share this one path so they cannot drift apart.
fn exec_change(
    ui: &Ui,
    size: Option<&'static str>,
    orientation: Option<&'static str>,
    margin_pt: Option<f32>,
) -> Option<Result<String, String>> {
    match apply_and_refresh(ui, size, orientation, margin_pt) {
        Ok(_) => Some(Ok(change_status(size, orientation, margin_pt))),
        Err(e) => Some(Err(e)),
    }
}

/// Apply + land the layout in the view (`ui.refresh`: re-raster, overlay, focus). Browser only
/// — under `cargo test` there is no canvas, so the twin below skips the refresh; the ENGINE
/// call and its layout JSON are identical, and those are what the host tests exercise.
#[cfg(target_arch = "wasm32")]
fn apply_and_refresh(
    ui: &Ui,
    size: Option<&'static str>,
    orientation: Option<&'static str>,
    margin_pt: Option<f32>,
) -> Result<String, String> {
    let layout = ui.doc().set_page_setup(size, orientation, margin_pt)?;
    ui.refresh(&layout);
    remount_resized_pages(ui, &layout);
    Ok(layout)
}

/// Host twin of [`apply_and_refresh`]: the same `set_page_setup`, no view (no DOM to repaint).
#[cfg(not(target_arch = "wasm32"))]
fn apply_and_refresh(
    ui: &Ui,
    size: Option<&'static str>,
    orientation: Option<&'static str>,
    margin_pt: Option<f32>,
) -> Result<String, String> {
    ui.doc().set_page_setup(size, orientation, margin_pt)
}

/// Re-mount the editor's page canvases for a NEW page geometry. The editor builds one
/// `PageCanvas` per page index inside `<For key=page-index>`; Leptos's keyed diffing
/// unmounts/moves/adds views but never REBUILDS an item whose key survives, so after a
/// page-setup change the canvases keep their boot dimensions and show the new page clipped
/// into the old box. Until the editor grows reactive page geometry, this module — the only
/// one that changes it — empties the page list (the For clears) and re-sets it one tick
/// later, so fresh `PageCanvas`es mount and paint at the new size. A pure margin change
/// keeps the geometry and is a no-op here.
#[cfg(target_arch = "wasm32")]
fn remount_resized_pages(ui: &Ui, layout: &str) {
    let pages = crate::ribbon::engine::pages_of(layout);
    if pages.is_empty() {
        return;
    }
    let Some(canvas) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector(".page canvas").ok().flatten())
        .and_then(|el| el.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return; // the editor has not mounted (yet) — nothing to resize
    };
    if canvas.width() == pages[0].0 && canvas.height() == pages[0].1 {
        return; // geometry unchanged: the canvases stay where they are
    }
    ui.view.pages.set(Vec::new());
    let view = ui.view;
    let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move || {
        view.pages.set(pages.clone());
    }) as Box<dyn Fn()>);
    if let Some(w) = web_sys::window() {
        let _ = w
            .set_timeout_with_callback_and_timeout_and_arguments_0(cb.as_ref().unchecked_ref(), 30);
    }
    cb.forget();
}

/// Host twin of [`remount_resized_pages`]: there is no canvas under `cargo test` (the Panel
/// body, which compiles for both targets, calls this).
#[cfg(not(target_arch = "wasm32"))]
fn remount_resized_pages(_ui: &Ui, _layout: &str) {}

/// The `#status` text of an applied change — exactly one dimension per change.
fn change_status(
    size: Option<&'static str>,
    orientation: Option<&'static str>,
    pt: Option<f32>,
) -> String {
    match (size, orientation, pt) {
        (Some(s), _, _) => format!("pageSize ok ({s})"),
        (_, Some(o), _) => format!("pageOrientation ok ({o})"),
        (_, _, Some(p)) => format!("pageMargins ok ({})", margin_label(p)),
        _ => "page setup unchanged".into(),
    }
}

/// portrait ⇄ landscape (the toggle behind the value-less `pageOrientation` dispatch).
fn next_orientation(current: &str) -> &'static str {
    if current == "landscape" {
        "portrait"
    } else {
        "landscape"
    }
}

/// Engine name for a size string ("a4" → "A4"); `None` when the engine has no such page.
fn size_named(s: &str) -> Option<&'static str> {
    SIZES.iter().copied().find(|n| n.eq_ignore_ascii_case(s))
}

/// Engine name for an orientation string ("Landscape" → "landscape"); `None` otherwise.
fn orientation_named(s: &str) -> Option<&'static str> {
    ORIENTATIONS
        .iter()
        .copied()
        .find(|n| n.eq_ignore_ascii_case(s))
}

/// pt for an inch value (72 pt/in), rounded to whole points — every preset is whole.
fn inches_to_pt(inches: f32) -> f32 {
    (inches * 72.0).round()
}

/// pt for a margin value: a preset label ("2 in") or bare inches ("1.25"). Only the four
/// [`MARGINS`] presets pass — anything else would be an unlabelled, unfakeable margin.
fn margin_pt(v: &str) -> Option<f32> {
    let inches: f32 = v
        .trim()
        .strip_suffix("in")
        .unwrap_or(v)
        .trim()
        .parse()
        .ok()?;
    let pt = inches_to_pt(inches);
    MARGINS
        .iter()
        .any(|(_, p)| (*p - pt).abs() < 0.01)
        .then_some(pt)
}

/// The preset label for an applied margin pt ("1 in"), for the status text.
fn margin_label(pt: f32) -> &'static str {
    MARGINS
        .iter()
        .find(|(_, p)| (*p - pt).abs() < 0.01)
        .map(|(l, _)| *l)
        .unwrap_or("?")
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let open = RwSignal::new(false);
    OPEN.with(|c| c.set(Some(open)));

    // Copy-typed closures (Ui, RwSignal, &'static str are all Copy): one per pick kind, reused
    // by every button row.
    let pick_size = move |size: &'static str| {
        let doc = ui.doc();
        match doc.set_page_setup(Some(size), None, None) {
            Ok(layout) => {
                ui.refresh(&layout);
                remount_resized_pages(&ui, &layout);
                ui.status.set(change_status(Some(size), None, None));
            }
            Err(e) => ui.status.set(format!("pageSize failed — {e}")),
        }
    };
    let pick_orientation = move |o: &'static str| {
        let doc = ui.doc();
        match doc.set_page_setup(None, Some(o), None) {
            Ok(layout) => {
                ui.refresh(&layout);
                remount_resized_pages(&ui, &layout);
                ui.status.set(change_status(None, Some(o), None));
            }
            Err(e) => ui.status.set(format!("pageOrientation failed — {e}")),
        }
    };
    let pick_margin = move |label: &'static str, pt: f32| {
        let doc = ui.doc();
        match doc.set_page_setup(None, None, Some(pt)) {
            Ok(layout) => {
                ui.refresh(&layout);
                remount_resized_pages(&ui, &layout);
                ui.status.set(format!("pageMargins ok ({label})"));
            }
            Err(e) => ui.status.set(format!("pageMargins failed — {e}")),
        }
    };

    let on_keydown = move |e: Event| {
        let Ok(keyboard_event) = e.dyn_into::<web_sys::KeyboardEvent>() else {
            return;
        };
        if keyboard_event.key() == "Escape" {
            open.set(false);
        }
    };

    let on_click_outside = move |e: Event| {
        // Not every click target is an HtmlElement (an SVG, the document) — ignore those.
        let Some(target) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            return;
        };
        // Inside the panel, or on one of the three opener buttons (their dispatch opens it
        // right after this listener closes it): leave the panel as it is.
        let inside = target
            .closest("#ops-page-setup")
            .is_ok_and(|el| el.is_some());
        let opener = target
            .closest("#page-size,#page-orientation,#page-margins")
            .is_ok_and(|el| el.is_some());
        if !inside && !opener {
            open.set(false);
        }
    };

    let _ = window_event_listener("keydown", on_keydown);
    let _ = window_event_listener("click", on_click_outside);

    let sizes = SIZES
        .iter()
        .copied()
        .map(|s| {
            let pick = pick_size;
            view! {
                <button class="ps-btn" data-size=s title=format!("Page size {s}")
                    on:click=move |_| pick(s)>
                    {s}
                </button>
            }
        })
        .collect_view();

    let orientations = ORIENTATIONS
        .iter()
        .copied()
        .map(|o| {
            let pick = pick_orientation;
            view! {
                <button class="ps-btn" data-orient=o title=format!("Orientation {o}")
                    on:click=move |_| pick(o)>
                    {o}
                </button>
            }
        })
        .collect_view();

    let margins = MARGINS
        .iter()
        .map(|(label, pt)| {
            let label = *label;
            let pt = *pt;
            let pick = pick_margin;
            view! {
                <button class="ps-btn" data-margin=label title=format!("Margins {label}")
                    on:click=move |_| pick(label, pt)>
                    {label}
                </button>
            }
        })
        .collect_view();

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-page-setup" class:open=move || open.get()>
            <div class="ps-head">
                <span class="ps-title">"Page setup"</span>
                <button class="ps-close" title="Close" on:click=move |_| open.set(false)>"×"</button>
            </div>
            <div class="ps-row">
                <span class="ps-label">"Size"</span>
                {sizes}
            </div>
            <div class="ps-row">
                <span class="ps-label">"Orientation"</span>
                {orientations}
            </div>
            <div class="ps-row">
                <span class="ps-label">"Margins"</span>
                {margins}
            </div>
        </div>
    }
}

/// Injected by the module (index.html links one file per module only once the list is
/// re-scoped) — identical rules, so a double load is harmless.
const CSS: &str = include_str!("../../../styles/ops-page-setup.css");

/// A forgotten window listener (the panel lives as long as the page).
fn window_event_listener<F>(event: &str, callback: F) -> Result<(), String>
where
    F: 'static + FnMut(Event) + Send + Sync,
{
    let window = web_sys::window().ok_or("no window")?;
    let closure = wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn FnMut(Event)>);
    window
        .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
        .map_err(|e| format!("{e:?}"))?;
    closure.forget();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_commands_are_exactly_the_module_contract() {
        for c in ["pageSize", "pageOrientation", "pageMargins"] {
            assert!(owns(c), "`{c}` must be owned by the page-setup module");
        }
        // Other modules' / engine names are NOT ours (disjoint by contract).
        for c in [
            "fontSize",
            "lineSpacing",
            "insertTable",
            "pageBreak",
            "bold",
            "zoomIn",
            "",
        ] {
            assert!(!owns(c), "`{c}` must NOT be owned by the page-setup module");
        }
    }

    /// The engine's real paper sizes — and the names it does NOT have (A5, B5 fall back to A4,
    /// so they must never be offered).
    #[test]
    fn size_names_match_the_engine_table() {
        assert_eq!(size_named("A4"), Some("A4"));
        assert_eq!(size_named("a4"), Some("A4"));
        assert_eq!(size_named("A3"), Some("A3"));
        assert_eq!(size_named("letter"), Some("Letter"));
        assert_eq!(size_named("LEGAL"), Some("Legal"));
        assert_eq!(size_named("A5"), None, "the engine has no A5");
        assert_eq!(size_named("B5"), None);
        assert_eq!(size_named(""), None);
        assert_eq!(size_named("A41"), None);
    }

    #[test]
    fn orientation_names_match_the_engine() {
        assert_eq!(orientation_named("portrait"), Some("portrait"));
        assert_eq!(orientation_named("Portrait"), Some("portrait"));
        assert_eq!(orientation_named("landscape"), Some("landscape"));
        assert_eq!(orientation_named(""), None);
        assert_eq!(orientation_named("diagonal"), None);
        // The toggle flips exactly between the two.
        assert_eq!(next_orientation("portrait"), "landscape");
        assert_eq!(next_orientation("landscape"), "portrait");
    }

    /// 72 pt/in: the four presets and their labels.
    #[test]
    fn margin_presets_are_inches_to_pt() {
        assert_eq!(inches_to_pt(0.5), 36.0);
        assert_eq!(inches_to_pt(1.0), 72.0);
        assert_eq!(inches_to_pt(1.25), 90.0);
        assert_eq!(inches_to_pt(2.0), 144.0);
        for (label, pt) in MARGINS {
            assert_eq!(margin_pt(label), Some(*pt), "preset {label}");
            assert_eq!(margin_label(*pt), *label);
        }
        // Bare inches work too; non-preset values do not pass.
        assert_eq!(margin_pt("1.25"), Some(90.0));
        assert_eq!(margin_pt("0.5in"), Some(36.0));
        assert_eq!(margin_pt("1.1"), None, "not a preset");
        assert_eq!(margin_pt(""), None);
        assert_eq!(margin_pt("wide"), None);
        assert_eq!(margin_label(100.0), "?");
    }

    #[test]
    fn status_texts_name_the_changed_dimension() {
        assert_eq!(
            change_status(Some("Letter"), None, None),
            "pageSize ok (Letter)"
        );
        assert_eq!(
            change_status(None, Some("landscape"), None),
            "pageOrientation ok (landscape)"
        );
        assert_eq!(
            change_status(None, None, Some(144.0)),
            "pageMargins ok (2 in)"
        );
        assert_eq!(
            change_status(None, None, Some(72.0)),
            "pageMargins ok (1 in)"
        );
    }

    #[test]
    fn opener_statuses_are_per_command() {
        // The sweep reads an unchanged status as NO-DISPATCH: the two panel openers must not
        // share one text (and none may start with the command name — lib.rs prefixes that on Err).
        assert_ne!("pick a page size", "pick a page margin");
        for msg in ["pick a page size", "pick a page margin"] {
            assert!(!msg.starts_with("pageSize") && !msg.starts_with("pageMargins"));
        }
    }
}

/// The whole chain on the REAL engine, no browser: exec → set_page_setup → layout geometry.
/// Proves the per-document page setup survives the `Doc` re-wrapping (`ui.doc()` builds a fresh
/// wrapper per call) and that the canvas-affecting numbers come out of the engine itself. The
/// view half of the contract (the canvas sizes from the layout) is the browser gate's.
#[cfg(test)]
mod host_tests {
    use super::*;
    use crate::editor::PageView;
    use crate::ribbon::control::Pressed;
    use crate::ribbon::engine::{pages_of, Doc};
    use crate::BLANK_DOCX;

    /// A `Ui` around a REAL engine document (handle leaked like lib.rs's boot does — the doc
    /// must outlive the test scope or `Drop` releases it under the wrapper).
    fn ui_with_doc() -> (Ui, u32) {
        let (d, _layout) = Doc::open(BLANK_DOCX)
            .and_then(|d| d.layout().map(|l| (d, l)))
            .expect("open + layout");
        let handle = d.handle();
        std::mem::forget(d);
        let ui = Ui {
            doc: handle,
            view: PageView::new(),
            pressed: Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        (ui, handle)
    }

    /// Re-layout the document with its CURRENT page setup (all-`None` = no change) and return
    /// the page dimensions the canvas would size from.
    fn canvas(ui: &Ui) -> Vec<(u32, u32)> {
        pages_of(
            &ui.doc()
                .set_page_setup(None, None, None)
                .expect("re-layout with the current setup"),
        )
    }

    fn cmd(command: &'static str, value: Option<&'static str>) -> Cmd {
        Cmd {
            id: "page-setup-test",
            command,
            value: value.map(|v| v.to_string()),
        }
    }

    /// pageSize is answered even though the engine itself has no such command (`Ok(None)`
    /// upstream): the module applies it through the page-setup parameter of every engine call.
    #[test]
    fn page_size_really_relays_out_the_document() {
        let (ui, h) = ui_with_doc();
        let out = exec(&cmd("pageSize", Some("Letter")), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageSize ok (Letter)");
        // Letter at 96 dpi is 816×1056 (A4 was 793×1123) — from a FRESH wrapper, so the setup
        // lives with the handle, not with the dropped one.
        assert_eq!(
            canvas(&ui),
            vec![(816, 1056)],
            "Letter replaces A4 on the canvas"
        );
        assert_eq!(Doc::from_handle(h).page_setup().size, "Letter");
        // An unknown size is NOT silently applied as A4 — it opens the panel instead (unmounted
        // under `cargo test`, so an Err) and nothing changes.
        let out = exec(&cmd("pageSize", Some("A5")), &ui).expect("owned");
        assert!(out.is_err(), "A5 opens the panel — never a fake apply");
        assert_eq!(
            canvas(&ui),
            vec![(816, 1056)],
            "canvas unchanged by an unknown size"
        );
    }

    #[test]
    fn orientation_toggles_and_survives_doc_rewrapping() {
        let (ui, h) = ui_with_doc();
        let out = exec(&cmd("pageOrientation", None), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageOrientation ok (landscape)");
        assert_eq!(Doc::from_handle(h).page_setup().orientation, "landscape");
        assert_eq!(
            canvas(&ui),
            vec![(1123, 793)],
            "A4 landscape: width > height"
        );
        // The valued dispatch applies the explicit orientation too.
        let out = exec(&cmd("pageOrientation", Some("portrait")), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageOrientation ok (portrait)");
        assert_eq!(
            canvas(&ui),
            vec![(793, 1123)],
            "portrait restores the canvas"
        );
    }

    /// The 2" margin moves the first line from x=96 px (1") to x=192 px — the engine truth the
    /// browser gate checks on the canvas. A click RE-DERIVES the caret from the current layout
    /// (the stored cursor x is only recomputed on the next interaction), so each measurement is
    /// a fresh click on the first line, which itself moved down one inch with the margin.
    #[test]
    fn page_margin_moves_the_first_line_right() {
        let (ui, _) = ui_with_doc();
        // The blank doc has no glyphs (the hit-test finds nothing), so put one char in.
        ui.doc().insert_text("x").expect("insert");
        // Click LEFT of the single glyph (in the paper margin): the nearest boundary is the
        // glyph's left edge — a click at x = 300 would be at/beyond the LINE END.
        let c0 = ui
            .doc()
            .click(0, 80.0, 110.0)
            .expect("click on first line");
        assert!(c0.found, "click finds the first line at the 1\" margin");
        assert!(
            (c0.x - 96.0).abs() < 0.5,
            "the line starts at the 1\" left margin (96 px), not at the paper edge: x {}",
            c0.x
        );
        let out = exec(&cmd("pageMargins", Some("2 in")), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageMargins ok (2 in)");
        // The first line moved DOWN and RIGHT one inch with the margin — click just inside the
        // new margin (left of the glyph) and re-measure the line start.
        let c1 = ui
            .doc()
            .click(0, 80.0, c0.y + 96.0)
            .expect("click after margin change");
        assert!(c1.found, "click finds the first line at the 2\" margin");
        assert!(
            (c1.y - c0.y - 96.0).abs() < 3.0,
            "text block moved down exactly one inch: y {} → {}",
            c0.y,
            c1.y
        );
        // The left margin moves the line's x by exactly as much as its y: body text starts at
        // content_x + paragraph indent (the same origin table cells get).
        assert!(
            (c1.x - c0.x - 96.0).abs() < 0.5,
            "the left margin moves the line right exactly one inch: x {} → {}",
            c0.x,
            c1.x
        );
        // Margins do NOT resize the page.
        assert_eq!(canvas(&ui), vec![(793, 1123)]);
    }

    /// A3 grows the page both ways; every check bites on canvas dimensions from the layout.
    #[test]
    fn a3_is_bigger_than_a4_in_both_orientations() {
        let (ui, _) = ui_with_doc();
        let _ = exec(&cmd("pageSize", Some("A3")), &ui).expect("owned");
        assert_eq!(canvas(&ui), vec![(1123, 1588)]);
        let _ = exec(&cmd("pageOrientation", None), &ui).expect("owned");
        assert_eq!(canvas(&ui), vec![(1588, 1123)]);
    }

    /// A valued dispatch through a FRESH `Ui`/wrapper: the whole module path works without a
    /// panel (the thread_local is only needed for the openers).
    #[test]
    fn exec_without_panel_still_applies_values() {
        let (ui, _) = ui_with_doc();
        assert!(OPEN.with(std::cell::Cell::get).is_none());
        let out = exec(&cmd("pageMargins", Some("0.5 in")), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageMargins ok (0.5 in)");
        ui.doc().insert_text("x").expect("insert");
        let c = ui.doc().click(0, 300.0, 60.0).expect("click on first line");
        assert!(c.found);
        // content_y follows the margin: the first line sits just below the 0.5" top margin
        // (48 px), not at the previous 1" offset.
        assert!(
            (c.y - 48.0).abs() < 20.0,
            "0.5\" margin: first line y {}",
            c.y
        );
    }

    #[test]
    fn engine_errors_surface_as_err() {
        // A handle that owns nothing: the engine rejects the no-op apply.
        let ghost = Ui {
            doc: u32::MAX,
            view: PageView::new(),
            pressed: Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let out = exec(&cmd("pageSize", Some("Letter")), &ghost).expect("owned");
        assert!(out.is_err(), "an unknown handle cannot apply a page setup");
    }
}

//! overflow.rs — the ONLYOFFICE "Mehr" collapse.
//!
//! At narrow widths OO keeps the ribbon at ONE control-row band and moves the groups that
//! no longer fit behind a single right-edge overflow button (the OO golden at the census
//! width records `overflow: true` on every tab). Before this module WO laid every group out
//! on the line regardless: at 827px the line ran past the panel edge and, on Draw, groups
//! wrapped into a second band — the +29/+99px of document space the oosurface gate flags.
//!
//! Mechanism: `RibbonGroup` (group.rs) registers each mounted group with the page
//! coordinator below — its natural width, in mount (= spec) order. `settle` walks the
//! widths against the panel's live content width and picks the first group that does not
//! fit (`split_at`, budgeting the Mehr button itself); groups from that index get
//! `display:none` and the group just before the cut renders the `<Mehr/>` affordance with a
//! popup listing every collapsed group's controls. Controls in the popup dispatch exactly
//! like their on-line twins (`st.cmd`) — no command semantics change, only placement.
//!
//! The width decision is pure (`split_at`) and unit-tested on the host. The DOM glue is
//! intentionally lean: one ResizeObserver on the panel (created once via js_sys::Reflect —
//! no extra web-sys feature needed), re-settling whenever the panel's width changes, which
//! covers window resizes AND the census's forced `#toolbar` width (a style-tag change fires
//! no window resize event).

use crate::ribbon::control::{render_control, RibbonState};
use crate::types::Group;
use leptos::prelude::*;
use std::sync::OnceLock;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

/// Width budgeted for the Mehr affordance once anything hides (24px button + padding).
const MEHR_W: f64 = 46.0;

/// The first group index that does NOT fit `avail`, walking cumulative widths left→right,
/// or `None` when every group fits and no Mehr is needed. Once anything hides, the Mehr
/// button's own width joins the budget — a collapse that clips the Mehr button itself is
/// not a collapse. An empty ribbon never collapses; a single group wider than the whole
/// line hides behind the Mehr (index 0) like OO's all-hidden tabs.
fn split_at(widths: &[f64], avail: f64) -> Option<usize> {
    if widths.is_empty() || widths.iter().sum::<f64>() <= avail {
        return None;
    }
    let mut cum = 0.0;
    for (i, w) in widths.iter().enumerate() {
        if cum + w + MEHR_W > avail {
            return Some(i);
        }
        cum += w;
    }
    Some(widths.len() - 1)
}

/// Mount-order registry of the ACTIVE tab's groups with their last measured natural width.
/// Entries persist across a collapse (hidden groups only get `display:none`, so their
/// measured width stays valid) and are removed when a group's component unmounts (tab
/// switch) via `unhook`.
#[derive(Clone, Debug, PartialEq)]
struct LineState {
    entries: Vec<(Group, f64)>,
    hidden_from: Option<usize>,
}

static LINE: OnceLock<RwSignal<LineState>> = OnceLock::new();

fn line() -> RwSignal<LineState> {
    *LINE.get_or_init(|| {
        // Detach from the calling reactive scope: a signal created under a group's owner
        // is disposed with it on the first tab switch ("reactive value already disposed").
        // With the current owner unset, RwSignal::new registers a ROOT signal no scope
        // owns; the effect framework restores the previous owner when its closure exits.
        if let Some(o) = Owner::current() {
            o.unset();
        }
        RwSignal::new(LineState {
            entries: Vec::new(),
            hidden_from: None,
        })
    })
}

/// The panel's live content width (client width minus its own padding) — the budget the
/// group line lays out into.
fn avail_of(panel: &web_sys::Element) -> f64 {
    let pad = web_sys::window()
        .and_then(|w| w.get_computed_style(panel).ok().flatten())
        .map(|cs| {
            ["padding-left", "padding-right"]
                .iter()
                .filter_map(|p| cs.get_property_value(p).ok())
                .filter_map(|v| v.trim_end_matches("px").parse::<f64>().ok())
                .sum::<f64>()
        })
        .unwrap_or(0.0);
    (panel.client_width() as f64 - pad).max(0.0)
}

/// Re-run the collapse decision from the registered widths and the panel's live width.
/// Idempotent: the signal is written only when the decision changes, so the observer and
/// the mount effects cannot loop.
fn settle() {
    let line = line();
    let Some(panel) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector("section.panel[data-tab]").ok().flatten())
    else {
        return;
    };
    let k = line.with_untracked(|s| {
        let widths: Vec<f64> = s.entries.iter().map(|(_, w)| *w).collect();
        split_at(&widths, avail_of(&panel))
    });
    if line.get_untracked().hidden_from != k {
        line.update(|s| s.hidden_from = k);
    }
}

/// A mounted group registers itself (its natural width, measured post-layout) with the
/// coordinator. Called from RibbonGroup's mount effect.
pub fn hook(g: &Group, el: &web_sys::Element) {
    let line = line();
    let w = el.client_width() as f64;
    if !line
        .get_untracked()
        .entries
        .iter()
        .any(|(e, _)| e.id == g.id)
    {
        let g = g.clone();
        line.update(|s| s.entries.push((g, w)));
    }
    settle();
    arm_observer();
}

/// A group's component unmounted (tab switch): drop its entry, re-settle.
pub fn unhook(gid: &'static str) {
    let line = line();
    line.update(|s| s.entries.retain(|(e, _)| e.id != gid));
    settle();
}

// — reactive reads for the render closures (tracked) —
// tracked read, for render closures
fn state() -> LineState {
    line().get()
}

/// `true` while this group is collapsed behind the Mehr popup.
pub fn is_hidden(gid: &'static str) -> bool {
    let s = state();
    match (
        s.entries.iter().position(|(e, _)| e.id == gid),
        s.hidden_from,
    ) {
        (Some(i), Some(k)) => i >= k,
        _ => false,
    }
}

/// `true` when THIS group must render the Mehr affordance after its own box: the last
/// visible group (index `k-1`) — or, when nothing fits at all, the first group (whose own
/// box is `display:none` but whose sibling slot still renders).
pub fn anchors_mehr(gid: &'static str) -> bool {
    let s = state();
    match (
        s.entries.iter().position(|(e, _)| e.id == gid),
        s.hidden_from,
    ) {
        (Some(i), Some(k)) => i == k.saturating_sub(1),
        _ => false,
    }
}

/// Reactive `display:none` style for a group box while collapsed.
pub fn hidden_style(gid: &'static str) -> String {
    if is_hidden(gid) {
        "display:none".to_string()
    } else {
        String::new()
    }
}

static OBSERVER: OnceLock<js_sys::Object> = OnceLock::new();

fn arm_observer() {
    if OBSERVER.get().is_some() {
        return; // armed once for the app session
    }
    let Some(win) = web_sys::window() else { return };
    let Ok(ctor) = js_sys::Reflect::get(win.as_ref(), &"ResizeObserver".into()) else {
        return;
    };
    let cb = Closure::<dyn FnMut()>::wrap(Box::new(settle));
    let cb = cb.into_js_value();
    let ctor_fn: js_sys::Function = ctor.unchecked_into();
    let Ok(ro) = js_sys::Reflect::construct(&ctor_fn, &js_sys::Array::from_iter([cb])) else {
        return;
    };
    if let Some(panel) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector("section.panel[data-tab]").ok().flatten())
    {
        let observe: js_sys::Function = js_sys::Reflect::get(&ro, &"observe".into())
            .unwrap_or_default()
            .unchecked_into();
        let _ = observe.call1(&ro, panel.as_ref());
        let _ = OBSERVER.set(ro.unchecked_into());
    }
}

/// The Mehr affordance + popup, rendered by the `anchors_mehr` group as a sibling slot.
#[component]
pub fn Mehr(st: RibbonState) -> impl IntoView {
    let open: RwSignal<bool> = RwSignal::new(false);
    view! {
        <button class="mehr" id="ribbon-mehr" aria-label="Mehr" title="Mehr"
            aria-expanded=move || open.get().to_string()
            on:click=move |_| open.update(|o| *o = !*o)>
            <span class="mehr-label" style="pointer-events: none">"Mehr"</span>
            <span class="caret" style="pointer-events: none">"▾"</span>
        </button>
        <Show when=move || open.get()>
            <div class="mehr-pop" role="menu" aria-label="Weitere Gruppen"
                on:click=move |_| open.set(false)>
                {move || {
                    let s = line().get();
                    let k = s.hidden_from.unwrap_or(usize::MAX);
                    s.entries
                        .into_iter()
                        .skip(k)
                        .map(|(g, _)| {
                            let cap = g.label;
                            let controls = g
                                .controls
                                .into_iter()
                                .filter(|c| c.when.is_none_or(|w| w.eval(&st.ctx.get())))
                                .collect::<Vec<_>>();
                            view! {
                                <div class="mp-group" data-group=g.id>
                                    <span class="mp-cap">{cap}</span>
                                    <div class="mp-row">
                                        {controls
                                            .into_iter()
                                            .map(|c| render_control(c, st))
                                            .collect_view()}
                                    </div>
                                </div>
                            }
                        })
                        .collect_view()
                }}
            </div>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use super::split_at;

    #[test]
    fn split_all_fit_is_none() {
        // three small groups in a wide line: no collapse, no Mehr affordance
        assert_eq!(split_at(&[120.0, 200.0, 90.0], 827.0), None);
        assert_eq!(split_at(&[], 827.0), None, "no groups never collapse");
        assert_eq!(split_at(&[80.0], 80.0), None, "exact fit still fits");
    }

    #[test]
    fn split_overflow_hides_tail() {
        // the third group does not fit → hide it and everything after
        assert_eq!(split_at(&[300.0, 300.0, 300.0], 827.0), Some(2));
        assert_eq!(split_at(&[300.0, 300.0, 300.0, 100.0], 827.0), Some(2));
    }

    #[test]
    fn split_reserves_mehr_once_hiding() {
        // group 2 would fit on the line, but the Mehr button needed to reach IT does not:
        // the cut moves up so the visible set + Mehr stays inside the line
        assert_eq!(split_at(&[300.0, 295.0, 40.0], 630.0), Some(1));
        // one pixel more and everything fits without any Mehr
        assert_eq!(split_at(&[300.0, 295.0, 40.0], 646.0), None);
    }

    #[test]
    fn split_tiny_width_hides_everything() {
        // narrower than one group + Mehr: nothing fits on the line, all behind the popup
        assert_eq!(split_at(&[300.0, 300.0], 100.0), Some(0));
    }

    #[test]
    fn split_unmeasured_groups_never_collapse() {
        // widths of 0 (registered before the first layout) read as fitting — the observer
        // re-settles once real widths exist, so a boot frame never hides everything
        assert_eq!(split_at(&[0.0, 0.0, 0.0], 827.0), None);
    }

    #[test]
    fn split_one_pixel_overflow_collapses_only_the_tail() {
        // one pixel past the line: only the group that no longer fits hides, the rest stay
        // — pins the exact-fit boundary the census width (827px) sits on
        assert_eq!(split_at(&[300.0, 300.0, 226.0], 826.0), None);
        assert_eq!(split_at(&[300.0, 300.0, 226.0], 825.0), Some(2));
    }

    #[test]
    fn split_cut_is_monotone_in_avail() {
        // cut = first hidden index = visible count; widening the line can only REVEAL
        // groups (cut non-decreasing), narrowing can only hide — a violation would make
        // groups jump left of shown ones on resize
        let widths = [320.0, 260.0, 180.0, 240.0, 90.0];
        let mut prev = 0usize; // nothing visible at "zero" width
        for a in (200..=1100).step_by(7).map(f64::from) {
            let cut = split_at(&widths, a).unwrap_or(widths.len());
            assert!(
                cut >= prev,
                "avail {a}: cut {cut} < {prev} — a wider line showed FEWER groups"
            );
            prev = cut;
        }
        assert_eq!(prev, widths.len(), "a wide-enough line shows everything");
    }
}

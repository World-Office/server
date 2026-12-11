//! Presence UI (`ribbon::ops::presence`): remote participants made visible.
//!
//! Two render surfaces, both driven ONLY by the CE-CLIENT co-edit link's cursor store
//! (`coedit::presence_seams` — the link's render-ready signals; no second source of truth):
//!
//! * **Remote cursor flags** (OO-style): per page, one colored caret line + a name label
//!   in the participant's roster color, placed by resolving the peer's path
//!   (`{"kind":"text","para","run","char"}`) against the live layout JSON (the same
//!   paragraphs/lines/chars geometry the view paints). The flag sits at the peer's HEAD
//!   (focus, else anchor) — where their next key would land.
//! * **The cloud tab's live participant count**: the recorded CR-CONTEXT deviation
//!   (`cloud-collab-count` was NOT ported) now ported LIVE — a non-interactive pill in the
//!   `cloud-info` group showing the session roster size (self included, exactly the "N in
//!   session" the status line announces).
//!
//! SOLO = ZERO INK: with an empty cursor store the flag layer mounts nothing (no divs, no
//! ink on the golden fullframe) and the pill sits only in the WOPI-only Cloud tab (never on
//! a plain boot). A degraded link clears the store (the count returns to 0) — a stale peer
//! flag never outlives its session.
//!
//! Style discipline (styles/ops-presence.css): presence is muted WITH COLOR, never
//! opacity — solid roster colors everywhere; the label text reads from the
//! `--wo-presence-label` theme var.

use leptos::prelude::*;
use serde_json::Value;

use super::coedit::{self, RemoteCursor};

/// Injected by the module — disjoint files, parallel tasks.
const CSS: &str = include_str!("../../../styles/ops-presence.css");

/// A stable color for a participant the roster does not describe (yet): a hash of the
/// user id over the service's palette shape. The coauthoring-service assigns a roster
/// color per join, so this is belt-and-braces for bare/unknown ids.
pub(crate) fn fallback_color(user_id: &str) -> &'static str {
    const PALETTE: [&str; 8] = [
        "#C0392B", "#2471A3", "#1E8449", "#B9770E", "#7D3C98", "#148F77", "#CA6F1E", "#5D6D7E",
    ];
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    user_id.hash(&mut h);
    PALETTE[(h.finish() as usize) % PALETTE.len()]
}

/// The `(para, char)` head of a co-edit path Json. Only `kind:"text"` resolves — the
/// layout coordinates are text-body coordinates (tables/slides are not laid out as body
/// paragraphs, so their peers' cursors stay invisible rather than misplaced).
pub(crate) fn para_char(path_json: &str) -> Option<(u64, u64)> {
    let v: Value = serde_json::from_str(path_json).ok()?;
    if v["kind"].as_str()? != "text" {
        return None;
    }
    Some((v["para"].as_u64()?, v["char"].as_u64()?))
}

/// Canvas-px spot of a cursor on a page (the overlay's coordinate space — `.sel`/`.caret`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spot {
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub h: f32,
}

/// One resolved flag: who, in what color, where.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placed {
    pub user_id: String,
    pub name: String,
    pub color: String,
    pub spot: Spot,
}

/// Where a `(para, char)` cursor sits in page pixels, per the live layout JSON (the
/// engine's `pages → paragraphs → lines → chars` geometry — the same numbers the canvas
/// paints, so flags land exactly on the glyphs).
///
/// Pure and forgiving: peers' cursors arrive against THEIR document version, which can be
/// ahead of ours (a not-yet-applied insert) or behind (our edit landed first) — a para or
/// char past our layout CLAMPS to the end of the nearest laid-out paragraph instead of
/// vanishing. `run` is ignored: the layout's chars are per paragraph, exactly like the op
/// path ("the remote engine locates the run from the char offset itself").
pub(crate) fn resolve_spot(layout: &Value, para: u64, ch: u64) -> Option<Spot> {
    let pages = layout.as_array()?;
    if pages.is_empty() {
        return None;
    }
    // Walk the laid-out paragraphs across pages in order — the paragraph index is global.
    let mut seen: u64 = 0;
    let mut found: Option<(usize, &Value)> = None;
    let mut last: Option<(usize, &Value)> = None;
    for (pi, page) in pages.iter().enumerate() {
        let Some(paras) = page["paragraphs"].as_array() else {
            continue;
        };
        for p in paras {
            last = Some((pi, p));
            if seen == para && found.is_none() {
                found = Some((pi, p));
            }
            seen += 1;
        }
    }
    // A para past the layout clamps to the last laid-out paragraph (their doc is ahead).
    let (pi, p, ch) = match found {
        Some((pi, p)) => (pi, p, ch),
        None => {
            let (pi, p) = last?;
            (pi, p, u64::MAX)
        }
    };
    let margin = pages[pi]["marginPx"].as_f64().unwrap_or(48.0) as f32;

    let Some(lines) = p["lines"].as_array().filter(|l| !l.is_empty()) else {
        // A paragraph with no laid-out lines (structurally empty): flag at the left margin.
        return Some(Spot {
            page: pi,
            x: margin,
            y: p["y"].as_f64().unwrap_or(0.0) as f32,
            h: (p["height"].as_f64().unwrap_or(18.0) as f32).max(12.0),
        });
    };

    // The first line whose char span contains `ch`; `u64::MAX` (clamped) falls through to
    // the paragraph end below.
    let mut acc: u64 = 0;
    for line in lines {
        let n = line["chars"]
            .as_array()
            .map(|c| c.len() as u64)
            .unwrap_or(0);
        let lx = line["x"].as_f64().unwrap_or(margin as f64) as f32;
        let ly = line["y"].as_f64().unwrap_or(0.0) as f32;
        let lh = (line["height"].as_f64().unwrap_or(18.0) as f32).max(12.0);
        if ch < acc + n {
            let chars = line["chars"].as_array().unwrap();
            let x = if ch == acc {
                lx
            } else {
                chars[(ch - acc) as usize]["x"]
                    .as_f64()
                    .map(|v| v as f32)
                    .unwrap_or(lx)
            };
            return Some(Spot {
                page: pi,
                x,
                y: ly,
                h: lh,
            });
        }
        acc += n;
    }
    // Paragraph end (or the clamp): the right edge of the last laid-out line.
    let line = lines.last()?;
    let lx = line["x"].as_f64().unwrap_or(margin as f64) as f32;
    let ly = line["y"].as_f64().unwrap_or(0.0) as f32;
    let lh = (line["height"].as_f64().unwrap_or(18.0) as f32).max(12.0);
    Some(Spot {
        page: pi,
        x: lx + line["width"].as_f64().unwrap_or(0.0) as f32,
        y: ly,
        h: lh,
    })
}

/// The link's render-ready cursors → this page's flags. One flag per user (the store is
/// keyed by user id; names/colors were joined with the roster at store time), placed at
/// the peer's HEAD. Peers whose path does not resolve (non-text, empty layout) are
/// skipped — never misplaced.
pub(crate) fn place_all(cursors: &[RemoteCursor], layout: &Value, page: usize) -> Vec<Placed> {
    cursors
        .iter()
        .filter_map(|c| {
            let (para, ch) = para_char(c.focus.as_deref().unwrap_or(&c.anchor))?;
            let spot = resolve_spot(layout, para, ch)?;
            if spot.page != page {
                return None;
            }
            Some(Placed {
                user_id: c.user_id.clone(),
                name: c.name.clone(),
                color: c.color.clone(),
                spot,
            })
        })
        .collect()
}

fn px(v: f32) -> String {
    format!("{}px", (v * 100.0).round() / 100.0)
}

/// The flag layer for one page: resolves the link's cursor store against the live layout,
/// keeps this page's flags, and mounts NOTHING when there are none (solo = zero ink — the
/// golden fullframe never sees a presence div).
#[component]
pub(crate) fn RemoteFlags(page: usize) -> impl IntoView {
    let Some((cursors, layout, _count)) = coedit::presence_seams() else {
        return view! { <></> }.into_any();
    };
    let placed = Memo::new(move |_| {
        let cur = cursors.get();
        let lay: Value = serde_json::from_str(&layout.get()).unwrap_or(Value::Null);
        place_all(&cur, &lay, page)
    });
    view! {
        <style>{CSS}</style>
        <Show when=move || !placed.get().is_empty()>
            <For
                each=move || placed.get()
                key=|p| p.user_id.clone()
                children=move |p| {
                    let pos = format!("left:{};top:{}", px(p.spot.x), px(p.spot.y));
                    let caret = format!("--rc-c:{};height:{}", p.color, px(p.spot.h));
                    let flag = format!("--rc-c:{}", p.color);
                    view! {
                        <div class="wo-remote-cursor" style=pos>
                            <div class="rc-caret" style=caret></div>
                            <div class="rc-flag" style=flag>{p.name}</div>
                        </div>
                    }
                }
            />
        </Show>
    }
    .into_any()
}

/// The cloud tab's LIVE participant count (`cloud-collab-count`, the recorded CR-CONTEXT
/// deviation now ported): the session roster size, self included — the same number the
/// status line announces ("N in session"). Non-interactive by spec (empty command), so it
/// renders a span, not a bus-dispatching button. On an unmounted/degraded link it reads 0.
pub fn collab_count_pill() -> AnyView {
    let count = coedit::collab_count_signal();
    view! {
        <span id="cloud-collab-count" class="btn" data-kind="button" data-command=""
            title="Connected users" aria-label="Connected users"
            style="pointer-events:none;cursor:default">
            <span class="icon" data-icon="Users" style="pointer-events:none">"Users"</span>
            <span class="caption" style="pointer-events:none;font-weight:600">
                {move || count.map(|c| c.get()).unwrap_or(0).to_string()}
            </span>
        </span>
    }
    .into_any()
}

// ---------------------------------------------------------------------------
// Tests — pure geometry on host (no browser, no network)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny two-page layout: page 0 one wrapped paragraph, page 1 an empty paragraph.
    fn layout() -> Value {
        serde_json::from_str(
            r##"[
            {"width":816,"height":1056,"marginPx":48,"paragraphs":[
                {"y":48,"height":40,"lines":[
                    {"x":48,"y":48,"width":300,"height":20,"chars":[
                        {"ch":"a","x":48,"y":48,"fontSizePt":11,"color":"#000"},
                        {"ch":"b","x":58,"y":48,"fontSizePt":11,"color":"#000"},
                        {"ch":"c","x":68,"y":48,"fontSizePt":11,"color":"#000"}]},
                    {"x":48,"y":68,"width":120,"height":20,"chars":[
                        {"ch":"d","x":48,"y":68,"fontSizePt":11,"color":"#000"},
                        {"ch":"e","x":58,"y":68,"fontSizePt":11,"color":"#000"}]}
                ]}]
            },
            {"width":816,"height":1056,"marginPx":48,"paragraphs":[
                {"y":60,"height":18,"lines":[]}
            ]}]"##,
        )
        .unwrap()
    }

    /// The head of a peer lands ON the glyph: char 1 of para 0 = the 'b' at x 58, on the
    /// page that laid the paragraph out, with the line's height.
    #[test]
    fn head_of_a_peer_sits_on_its_glyph() {
        let s = resolve_spot(&layout(), 0, 1).expect("para 0 resolves");
        assert_eq!(s.page, 0);
        assert_eq!(s.x, 58.0);
        assert_eq!(s.y, 48.0);
        assert_eq!(s.h, 20.0);
    }

    /// A wrapped line: char 4 (the 'e') is on line 2 (y 68). The first char of a line sits
    /// at the line's left edge.
    #[test]
    fn wrapped_lines_follow_the_char_span() {
        let s = resolve_spot(&layout(), 0, 4).expect("char 4 resolves");
        assert_eq!((s.x, s.y), (58.0, 68.0), "char 4 sits on the 'e' on line 2");
        let s = resolve_spot(&layout(), 0, 3).expect("char 3 resolves");
        assert_eq!(
            (s.x, s.y),
            (48.0, 68.0),
            "a line's first char = the line's left edge"
        );
        let s = resolve_spot(&layout(), 0, 0).expect("char 0 resolves");
        assert_eq!((s.x, s.y), (48.0, 48.0), "line start = line left edge");
    }

    /// Paragraph end: past the last char → the right edge of the LAST line.
    #[test]
    fn paragraph_end_is_the_last_line_right_edge() {
        let s = resolve_spot(&layout(), 0, 5).expect("end of para");
        assert_eq!((s.x, s.y), (168.0, 68.0), "48 + 120 = right edge");
        let s = resolve_spot(&layout(), 0, 99).expect("way past the end clamps");
        assert_eq!((s.x, s.y), (168.0, 68.0));
    }

    /// A peer whose doc is AHEAD of ours (a para we have not laid out yet) clamps to the
    /// last laid-out paragraph — the flag stays visible, never vanishes.
    #[test]
    fn a_para_we_do_not_have_clamps_to_the_last_one() {
        let s = resolve_spot(&layout(), 7, 0).expect("clamped");
        assert_eq!(s.page, 1, "the last laid-out paragraph's page");
        assert_eq!(s.x, 48.0, "empty paragraph → left margin");
        assert_eq!(s.y, 60.0);
    }

    /// Empty paragraph: no lines → the left margin at the paragraph's y.
    #[test]
    fn empty_paragraph_flags_at_the_left_margin() {
        let s = resolve_spot(&layout(), 1, 0).expect("empty para resolves");
        assert_eq!(s.page, 1);
        assert_eq!(s.x, 48.0);
        assert_eq!(s.y, 60.0);
    }

    /// Non-text paths (tables) and garbage never resolve — a flag would be misplaced, so
    /// it is skipped, not drawn.
    #[test]
    fn non_text_paths_do_not_resolve() {
        assert!(para_char(
            r#"{"kind":"table","table":0,"row":0,"cell":0,"para":0,"run":0,"char":1}"#
        )
        .is_none());
        assert!(para_char("{not json").is_none());
        assert!(
            para_char(r#"{"kind":"text","para":0,"run":0}"#).is_none(),
            "missing char"
        );
        assert!(
            para_char(r#"{"kind":"text","para":0,"char":1}"#).is_some(),
            "run is optional (the layout is per paragraph, runs are ignored)"
        );
        assert!(resolve_spot(&Value::Null, 0, 0).is_none());
        assert!(resolve_spot(&serde_json::json!([]), 0, 0).is_none());
    }

    /// `place_all` keeps only THIS page's flags, at the peer's head (focus wins over
    /// anchor), carrying the store's names/colors verbatim.
    #[test]
    fn place_all_keeps_this_page_at_the_head() {
        let cursors = vec![
            RemoteCursor {
                user_id: "u-a".into(),
                name: "Alice".into(),
                color: "#E74C3C".into(),
                anchor: r#"{"kind":"text","para":0,"run":0,"char":1}"#.into(),
                focus: Some(r#"{"kind":"text","para":0,"run":0,"char":3}"#.into()),
            },
            RemoteCursor {
                user_id: "u-b".into(),
                name: "Bob".into(),
                color: "#2471A3".into(),
                anchor: r#"{"kind":"text","para":1,"run":0,"char":0}"#.into(),
                focus: None,
            },
        ];
        let page0 = place_all(&cursors, &layout(), 0);
        assert_eq!(page0.len(), 1);
        assert_eq!(page0[0].name, "Alice");
        assert_eq!(
            page0[0].spot,
            resolve_spot(&layout(), 0, 3).unwrap(),
            "head"
        );
        let page1 = place_all(&cursors, &layout(), 1);
        assert_eq!(page1.len(), 1);
        assert_eq!(page1[0].name, "Bob");
        // An unresolvable peer is skipped, never misplaced.
        let junk = vec![RemoteCursor {
            user_id: "u-c".into(),
            name: "Cara".into(),
            color: "#1E8449".into(),
            anchor: r#"{"kind":"table","table":0,"row":0,"cell":0,"para":0,"run":0,"char":0}"#
                .into(),
            focus: None,
        }];
        assert!(place_all(&junk, &layout(), 0).is_empty());
    }

    /// The fallback palette is a deterministic function of the id (stable across renders)
    /// and always yields a palette entry.
    #[test]
    fn fallback_colors_are_stable() {
        for id in ["a", "b", "wopi_42", "user-with-a-very-long-uuid"] {
            let c = fallback_color(id);
            assert!(c.starts_with('#') && c.len() == 7, "{c} is a hex color");
            assert_eq!(fallback_color(id), c, "stable for {id}");
        }
    }

    /// The presence discipline in the shipped CSS: muted WITH COLOR, never opacity (not a
    /// single `opacity` token), and the label text reads the theme var.
    #[test]
    fn css_mutes_with_color_never_opacity() {
        assert!(
            !CSS.contains("opacity:"),
            "no opacity property anywhere in ops-presence.css"
        );
        assert!(
            !CSS.contains("rgba"),
            "no alpha colors — muting is done with solid color"
        );
        assert!(
            !CSS.contains("hsla"),
            "no alpha colors — muting is done with solid color"
        );
        assert!(
            CSS.contains("--wo-presence-label"),
            "label text comes from the theme var"
        );
        assert!(
            CSS.contains("pointer-events: none"),
            "flags never take clicks"
        );
        assert!(
            CSS.contains(".wo-remote-cursor"),
            "the flag layer class ships"
        );
    }
}

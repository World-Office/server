//! The small shared view-model of the shell: page geometry, the overlay the format app
//! paints, and the tiny style-string builders the canvas overlay uses. Pure data — no
//! signals, no DOM — so every bit here is host-testable.
//!
//! The shell only DRAWS an overlay; what the markers mean is the format app's business
//! (word: caret + selection; sheet: cell cursor + range; pdf: highlight annotation…). The
//! app fills an [`Overlay`], the canvas layer positions `<div>`s from it.

/// One rectangle in canvas px. The engine-independent twin of the word app's `Rect`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

/// One arbitrary marker: a rectangle on `page` carrying a CSS class (and an optional label)
/// the app assigned. The shell draws `div.<class>` at the rect and nothing more — the MEANING
/// (comment anchor, shape handle, search hit, gridline…) lives in the app.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub page: usize,
    pub rect: Rect,
    pub class: String,
    pub label: Option<String>,
}

impl Marker {
    pub fn new(page: usize, rect: Rect, class: impl Into<String>) -> Self {
        Self {
            page,
            rect,
            class: class.into(),
            label: None,
        }
    }
}

/// Cheap overlay state, drawn as absolutely-positioned `<div>`s on top of the page canvases.
/// Mutating it never costs a page repaint — the pixels (`rev`) and the overlay are separate
/// signals, exactly the word app's rule.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    /// `(page, x, y)` in canvas px — the format app's caret model; the shell draws a thin
    /// blinking bar if set. NO caret logic lives here: the app computes it from its own
    /// hit-test.
    pub caret: Option<(usize, f32, f32)>,
    /// Per page: selection rects.
    pub selection: Vec<Vec<Rect>>,
    /// Arbitrary app markers.
    pub markers: Vec<Marker>,
}

impl Overlay {
    /// The selection rects of one page (empty when the page has none).
    pub fn selection_on(&self, page: usize) -> &[Rect] {
        self.selection.get(page).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The markers assigned to one page, in table order.
    pub fn markers_on(&self, page: usize) -> impl Iterator<Item = &Marker> + '_ {
        self.markers.iter().filter(move |m| m.page == page)
    }
}

/// `f32` → css px string, rounded to 2 decimals (keeps the DOM diffable and the strings
/// short — same formatting as the word overlay). `-0.0` normalizes to `0`: the coordinate
/// math's `max(0.0)` can leave a negative zero and `left:-0px` is noise.
pub fn px(v: f32) -> String {
    let v = v + 0.0; // IEEE: -0.0 + 0.0 = +0.0
    format!("{}px", (v * 100.0).round() / 100.0)
}

/// The inline `style` of an absolutely-positioned overlay div (selection rect / marker).
pub fn rect_style(r: Rect) -> String {
    format!(
        "left:{};top:{};width:{};height:{}",
        px(r.x),
        px(r.y),
        px(r.w),
        px(r.h)
    )
}

/// The inline `style` of the caret bar (2 px wide, a hair taller than the line — the word
/// app's shape; the app positions it, the shell fixes the form).
pub fn caret_style(x: f32, y: f32) -> String {
    format!(
        "left:{};top:{};width:2px;height:18px;position:absolute;pointer-events:none",
        px(x),
        px(y)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_style_positions_and_sizes() {
        let s = rect_style(Rect::new(10.25, 0.0, 401.5, 22.0));
        assert_eq!(s, "left:10.25px;top:0px;width:401.5px;height:22px");
    }

    #[test]
    fn px_rounds_to_two_decimals() {
        assert_eq!(px(1.0 / 3.0), "0.33px");
        assert_eq!(px(-0.0), "0px"); // no "-0px" on a normalized zero
        assert_eq!(px(48.0), "48px");
    }

    #[test]
    fn caret_style_is_an_absolute_non_clickable_bar() {
        let s = caret_style(3.0, 40.0);
        assert!(s.contains("left:3px;top:40px"), "{s}");
        assert!(s.contains("position:absolute"), "{s}");
        assert!(s.contains("pointer-events:none"), "{s}");
    }

    #[test]
    fn overlay_defaults_to_a_blank_page_set() {
        let o = Overlay::default();
        assert_eq!(o.caret, None);
        assert!(o.selection.is_empty());
        assert!(o.markers.is_empty());
        assert!(o.selection_on(0).is_empty());
        assert_eq!(o.markers_on(0).count(), 0);
    }

    #[test]
    fn overlay_slices_selection_and_markers_per_page() {
        let o = Overlay {
            caret: Some((1, 5.0, 6.0)),
            selection: vec![vec![Rect::new(0.0, 0.0, 1.0, 1.0)], vec![]],
            markers: vec![
                Marker::new(0, Rect::new(1.0, 1.0, 2.0, 2.0), "hit"),
                Marker::new(2, Rect::new(3.0, 3.0, 4.0, 4.0), "hit"),
            ],
        };
        assert_eq!(o.selection_on(0).len(), 1);
        assert_eq!(o.selection_on(1).len(), 0); // past-the-end page is empty, not a panic
        let on2: Vec<_> = o.markers_on(2).collect();
        assert_eq!(on2.len(), 1);
        assert_eq!(on2[0].class, "hit");
        assert_eq!(o.caret, Some((1, 5.0, 6.0)));
    }
}

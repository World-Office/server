//! wo-core-math — the dependency-free scalar decision core of World-Office.
//!
//! Only the arithmetic two hosts (the editor shell and the ribbon) must agree on
//! byte-for-byte lives here: the co-edit revision bookkeeping and the zoom/fit rule.
//! Scalar types only — no allocation, no I/O, no state — so the pure core stays
//! checkable by formal verification profiles and compiles into any host verbatim.

/// A gap on a user's op stream: `revision` is past the next expected op (`head + 1`).
/// Saturating on `head` keeps the predicate total — a u64::MAX head wraps, never panics.
pub fn missed(head: u64, revision: u64) -> bool {
    revision > head.saturating_add(1)
}

/// One op receipt advances a watermark to the higher of the old head and the revision.
pub fn advance(head: u64, revision: u64) -> u64 {
    if revision > head {
        revision
    } else {
        head
    }
}

/// The fetch range that heals a stream up to `revision` as an inclusive `(lo, hi)`:
/// everything after the head when ops were missed, else just the revision again
/// (a plain reconnect has nothing older to re-ask for).
pub fn catch_up_range(head: u64, revision: u64) -> (u64, u64) {
    if missed(head, revision) {
        (head.saturating_add(1), revision)
    } else {
        (revision, revision)
    }
}

/// Fit zooms are whole percents, clamped low at OO's 25% floor.
pub const FIT_MIN_PCT: u32 = 25;
/// The on-open autofit NEVER scales above 100% — OO's measured default-view rule.
pub const AUTOFIT_MAX_PCT: u32 = 100;
/// The explicit fit-to-width/page cap: OO zooms up to 500% when the user asks.
pub const FIT_MAX_PCT: u32 = 500;
/// The on-open default view's gutter, all sides together, in CSS px.
pub const AUTOFIT_MARGIN_PX: f64 = 20.0;
/// The explicit fit gutter, all sides together, in CSS px.
pub const FIT_MARGIN_PX: f64 = 48.0;

/// The degenerate branch of the fit rule, hoisted as its own scalar fn: an
/// unmeasurable page (zero width, or a non-finite raw scale) resets the zoom
/// to 100% — never scale. `fit_pct` returns this on `!raw_pct.is_finite()` and
/// `autofit_pct` on a zero-width page. Zero-arity and scalar-only so the
/// formal-verification profile can capture it (see anneal/README.md).
pub fn fit_zoom_empty_page() -> u32 {
    100
}

/// One fit zoom as a whole percent: floor the raw scale percent into `[min, max]`.
/// A non-finite raw (an unmeasurable page or container) falls back to 100 — never scale.
pub fn fit_pct(raw_pct: f64, min_pct: u32, max_pct: u32) -> u32 {
    if !raw_pct.is_finite() {
        return fit_zoom_empty_page();
    }
    let pct = raw_pct.floor();
    if pct < f64::from(min_pct) {
        return min_pct;
    }
    if pct > f64::from(max_pct) {
        return max_pct;
    }
    pct as u32
}

/// The on-open zoom percent: `min(100, floor((view_w - 20) * 100 / page_w))`, clamped
/// into [25, 100]. Divide-then-multiply keeps the exact op order the ribbon had inline.
pub fn autofit_pct(view_w: f64, page_w: f64) -> u32 {
    fit_pct(
        (view_w - AUTOFIT_MARGIN_PX) / page_w * 100.0,
        FIT_MIN_PCT,
        AUTOFIT_MAX_PCT,
    )
}

/// The explicit fit-to-width percent: floor((view_w - 48) * 100 / page_w) in [25, 500].
pub fn fit_width_pct(view_w: f64, page_w: f64) -> u32 {
    fit_pct(
        (view_w - FIT_MARGIN_PX) / page_w * 100.0,
        FIT_MIN_PCT,
        FIT_MAX_PCT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missed_exact_next_op_is_no_gap() {
        assert!(!missed(0, 1), "the first op is always in order");
        assert!(!missed(5, 6));
        assert!(!missed(0, 0));
    }

    #[test]
    fn missed_flags_only_a_true_gap() {
        assert!(missed(0, 2), "rev 2 with head 0 skips rev 1");
        assert!(missed(5, 7));
        assert!(!missed(5, 5), "a replayed op is not a gap");
    }

    #[test]
    fn missed_saturates_at_u64_max() {
        assert!(
            !missed(u64::MAX, u64::MAX),
            "head + 1 saturates, never wraps"
        );
        assert!(!missed(u64::MAX, 0));
    }

    #[test]
    fn advance_takes_the_higher_revision() {
        assert_eq!(advance(0, 1), 1);
        assert_eq!(advance(5, 3), 5, "an old replay does not rewind the head");
        assert_eq!(advance(5, 5), 5);
        assert_eq!(advance(0, 0), 0);
    }

    #[test]
    fn advance_is_total_at_u64_max() {
        assert_eq!(advance(u64::MAX, u64::MAX), u64::MAX);
        assert_eq!(advance(u64::MAX, 1), u64::MAX);
    }

    #[test]
    fn catch_up_range_gap_fetches_the_missed_stretch() {
        assert_eq!(catch_up_range(5, 8), (6, 8), "head + 1 ..= revision");
        assert_eq!(catch_up_range(0, 3), (1, 3));
    }

    #[test]
    fn catch_up_range_no_gap_reasks_only_the_revision() {
        assert_eq!(catch_up_range(5, 6), (6, 6));
        assert_eq!(catch_up_range(4, 4), (4, 4));
    }

    #[test]
    fn catch_up_range_saturates_at_u64_max() {
        assert_eq!(catch_up_range(u64::MAX, u64::MAX), (u64::MAX, u64::MAX));
        assert_eq!(catch_up_range(u64::MAX, 2), (2, 2));
    }

    #[test]
    fn fit_pct_floors_to_a_whole_percent() {
        assert_eq!(fit_pct(66.6, 25, 500), 66);
        assert_eq!(fit_pct(195.7, 25, 500), 195);
        assert_eq!(fit_pct(70.0, 25, 500), 70);
    }

    #[test]
    fn fit_pct_clamps_low() {
        assert_eq!(fit_pct(24.9, 25, 500), 25);
        assert_eq!(fit_pct(0.5, 25, 500), 25);
        assert_eq!(
            fit_pct(-3.0, 25, 500),
            25,
            "a container under the margin goes to the floor"
        );
    }

    #[test]
    fn fit_pct_clamps_high() {
        assert_eq!(fit_pct(999.0, 25, 500), 500);
        // the [25, 400] bound pair must clamp exactly the same way
        assert_eq!(fit_pct(999.0, 25, 400), 400);
        assert_eq!(fit_pct(400.0, 25, 400), 400);
    }

    #[test]
    fn fit_pct_exact_bounds_pass_through() {
        assert_eq!(fit_pct(25.0, 25, 500), 25);
        assert_eq!(fit_pct(500.0, 25, 500), 500);
    }

    #[test]
    fn fit_pct_degenerate_scale_is_100() {
        assert_eq!(fit_pct(f64::NAN, 25, 500), 100);
        assert_eq!(fit_pct(f64::INFINITY, 25, 500), 100);
        assert_eq!(fit_pct(f64::NEG_INFINITY, 25, 500), 100);
    }

    #[test]
    fn autofit_pct_never_above_100() {
        // 1600px window, 816px page: (1580 / 816) * 100 = 193.6 -> capped at 100
        assert_eq!(autofit_pct(1600.0, 816.0), 100);
    }

    #[test]
    fn autofit_pct_shrinks_only_when_overflowing() {
        // 800px window, 816px page: (780 / 816) * 100 = 95.58 -> 95
        assert_eq!(autofit_pct(800.0, 816.0), 95);
    }

    #[test]
    fn autofit_pct_floor_clamps_to_25() {
        // 100px window, 793px page: (80 / 793) * 100 = 10.09 -> clamped to 25
        assert_eq!(autofit_pct(100.0, 793.0), 25);
    }

    #[test]
    fn autofit_pct_degenerate_page_is_100() {
        assert_eq!(autofit_pct(1600.0, 0.0), 100);
    }

    #[test]
    fn fit_zoom_empty_page_is_the_shared_degenerate_percent() {
        // the hoisted degenerate branch itself, and the two callers that share it
        assert_eq!(fit_zoom_empty_page(), 100);
        assert_eq!(fit_pct(f64::NAN, 25, 500), fit_zoom_empty_page());
        assert_eq!(autofit_pct(1600.0, 0.0), fit_zoom_empty_page());
    }

    #[test]
    fn fit_width_pct_uses_the_wide_gutter() {
        // (1600 - 48) / 793 * 100 = 195.7 -> 195
        assert_eq!(fit_width_pct(1600.0, 793.0), 195);
        // (100000 - 48) / 793 * 100 = 12604.5 -> clamped to 500
        assert_eq!(fit_width_pct(100_000.0, 793.0), 500);
        assert_eq!(fit_width_pct(100.0, 793.0), 25);
    }
}

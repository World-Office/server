//! # wo-editor-shell — the generic Leptos editor substrate
//!
//! The format-agnostic half of every World-Office editor. The format apps
//! (`apps/web/apps/ribbon-leptos` = word, then sheet / slide / visio / pdf) are THIN binaries
//! on top of this crate: each supplies the format-specific brain (its engine, its command
//! meanings, its markers) and takes the shared plumbing from here.
//!
//! Modules:
//! * [`docclient`] — the ONE place that talks to the docserver over `/api/documents`
//!   (`new_document` / `load_contents` / `save_contents`). Moved verbatim from the word app's
//!   `src/ribbon/ops/docclient.rs`, which is now a re-export of this module.
//! * [`conversion`] — `/api/conversion/convert` (format in → format out) for export/import.
//! * [`canvas`] — [`canvas::CanvasPageView`]: pages of RGBA bytes → `<canvas>`es, plus the
//!   overlay layer (absolutely-positioned `<div>`s: selection rects, caret, arbitrary
//!   markers), wheel/scroll and a click callback in canvas px. NO text input, NO caret
//!   model — those stay word-specific.
//! * [`command_bus`] — the generalized ops registry: modules register their OWNED command
//!   names, dispatch is first-owner-wins, ownership is disjoint by construction, and
//!   [`command_bus::CommandBus::audit`] reports commands dispatched into the void or owned
//!   but never dispatched (the word app's invariant, generalized).
//! * [`app_frame`] — the outer chrome the five editors share: a data-driven command bar
//!   (plain `(tab, [control])` spec — not the word ribbon generator), the status line, the
//!   file menu (open/save/export via docclient + conversion), the one-document session
//!   ([`app_frame::DocSession`]) and the `?doc=` / `?doc_id=` / blank boot.
//! * [`model`] — the small shared view-model: [`model::Rect`], [`model::Marker`],
//!   [`model::Overlay`], and the style-string builders.
//!
//! State is signals ([`leptos::prelude::RwSignal`]); every network call is an `async fn`
//! returning `Result<_, String>` (a failed round-trip is a status-line sentence, never a
//! panic) with the same injectable transport seam [`docclient`] uses, so the whole crate is
//! unit-testable on the host with no browser and no async runtime.

pub mod app_frame;
pub mod canvas;
pub mod coedit;
pub mod command_bus;
pub mod conversion;
pub mod converge;
pub mod docclient;
pub mod model;
pub mod transform;
pub mod wopi;

#[cfg(test)]
pub(crate) mod test_util {
    /// Drive one async fn to completion on the host test thread. The crate has no async
    /// runtime (and must not grow one for tests): every host future here completes on the
    /// FIRST poll — the mock transport or the honest host-err has no await point in between —
    /// so a bare `poll` is a faithful executor, no tokio/smol dependency needed.
    pub(crate) fn block_on_first_poll<F: std::future::Future>(f: F) -> F::Output {
        let mut f = Box::pin(f);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        loop {
            if let std::task::Poll::Ready(out) = f.as_mut().poll(&mut cx) {
                return out;
            }
            panic!("shell futures must not park on the host (mock/host-err paths are immediate)");
        }
    }
}

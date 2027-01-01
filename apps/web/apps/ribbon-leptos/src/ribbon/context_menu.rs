//! The OO-equivalent right-click context menu (PARITY-CONTEXT-SIDEBAR). OO's text-doc menu
//! (live-verified census, `gate/oosurface/surfaces-oo.json`) carries 11 direct items —
//! Cut / Copy / Paste / Print selection / Page break before / Keep lines together /
//! Paragraph advanced settings / Add comment / Link / Formatting as style / AI — with
//! separators between those groups. This module renders the same surface (`#ctx-menu`,
//! `role=menu`, one `role=menuitem` per entry, OO geometry: 210px wide, 26px rows, 9px
//! separators) and dispatches every item through the ribbon's normal pipeline:
//! Cut/Copy/Paste → clipboard, Add comment → comments, Link → links, Page break before →
//! the engine's structure op, AI → the AI assistant; Print selection / Keep lines together /
//! Paragraph advanced settings / Formatting as style name commands OO owns but this editor
//! has no engine op for — they stay on the menu and answer from the [`ops::UNAVAILABLE`]
//! register (`"(not available — <reason>)"`), exactly what their ribbon twins say. No fake
//! success.
//!
//! X-CTX-WIRE adds the ledger rows whose command the bus ALREADY carries — the OO captions
//! `Align left` / `Align center` / `Align right` (textShapeAlignLeft/Center/Right) and
//! `Bring forward` / `Send backward` (textArrangeForward/Backward) — as plain `CtxItem::Cmd`
//! rows wired to the ribbon's own `alignLeft` / `alignCenter` / `alignRight` (the Home tab's
//! paragraph alignment, Ctrl+L's twin: an engine format op) and `bringForward` /
//! `sendBackward` (the Layout tab's Arrange controls: `ops::shapes`). They act on what the
//! editor has — the caret's paragraph, the selected shape — and a selection the real
//! right-click collapses is the measured backlog of the opener, not of these rows. A caption
//! whose op the bus lacks is NOT shipped and NOT answered with a no-op: every row left out
//! and its mechanism is named in `docs/ctx-menu-wiring.md`.
//!
//! X-CHART2-WIRE adds the OBJECT menu — the menu OO shows for a selected chart — as a second
//! item set, [`OBJECT_ITEMS`], chosen by target: when the ENGINE's selection is a chart (the
//! `selected` flag `insert-chart` sets and the click gesture `select_chart_at` flips, read
//! from the model at open time — [`chart_selected_in_model`]), the right-click offers the
//! object rows instead of the text rows ([`items_for`]); otherwise the text menu, unchanged.
//! The rows ride the bus the ribbon already has, honestly: Bring to foreground / Send to
//! background are `ops::shapes`' z-order pair taken to the end (the engine's
//! `bring-forward` / `send-backward`, which reorder a selected chart among the charts); Chart
//! data table is `ops::chart` reading the chart's table from the model (a read, said to be
//! one); the four distribute rows are `ops::shapes`' honest `Err` — one selected object is
//! not enough to distribute, and the engine has no distribute op yet — never a no-op `ok`.
//! The row set is a `&[CtxItem]` like the text menu (same `CtxItem`, same order discipline,
//! pinned by the tests); `menu_height_of` follows whichever set is shown.
//!
//! X-CTX2-WIRE — the rows whose op the bus ALREADY carried and the menu lacked (the ledger's
//! "WO surface elsewhere" block). NO new op, no new handler: each row below is a command the
//! ribbon's own control dispatches today, sent exactly as that control sends it.
//! * OBJECT menu: the eight chart element toggles ([`CtxItem::Toggle`]) are `#chart-elements`'
//!   checklist items one for one — caption, command (`chartElements`), token — and their
//!   `aria-checked` is the model's (the pressed set [`toggle_on`] reads, the checklist's own
//!   source; the op is L3-proven through X-CHART3's save→reload); Edit data is the Chart
//!   Design tab's `editChartData`; the wrap rows are the `#chart-wrapping` select's four
//!   options under OO's captions (`tight` lands as the square wrap — `ops::chart` says so).
//! * TEXT menu: Justify closes the align trio on the Home tab's fourth alignment
//!   (`alignJustify`, the engine's `{"align":"justify"}`); Merge shapes is the Draw tab's
//!   control (`ops::shapes`); Accept change / Reject change are the Review tab's pair
//!   (`ops::revisions`) resolving the change at the caret — the op is the gate, not the menu
//!   (OO shows them on a revision; the engine resolves the one under the caret or opens the
//!   review panel saying there is none); Insert caption is the References tab's Caption panel
//!   (`ops::fields`); Edit header is the Header & Footer tab's Header panel (`ops::headers`).
//! * Named deferrals — a caption whose op does not exist is NOT shipped and NOT a no-op row:
//!   vertical align (Align top / middle / bottom — `align-shapes` is a value of the Layout
//!   select, no vertical op for a caret), Save as picture / Replace image / Crop / Actual size
//!   / Convert to shape / Rotate (no image-editing ops), Remove link / Copy hyperlink address
//!   / Edit link (`ops::links` owns `link` only), Content control settings / Remove content
//!   control (no ops; `insertContentControl` only), Edit points / Edit wrap boundary (no point
//!   or contour model — Phase 5 / WO-22), Group / Ungroup (`group-shapes` groups only, no
//!   ungroup op), the wrap rows Through / In front of text / Behind text (no engine token for
//!   the first two; `behind-text` parses as the no-wrap float the `inline` row already lands),
//!   Text direction / Drop cap (value selects of the table menu, no caret target), the
//!   table-menu rows (the menu has no table context yet), and the spell-check trio (no per-word
//!   ignore op, no dictionary). The bus carries a few more the task did not name — undo/redo,
//!   the TOC family, Select language, Bullets and numbering, Select all — they stay rows for
//!   a later wire, listed here so nothing is silent. Cut / Copy / Paste keep shipping as the
//!   clipboard module's rows; on a plain-http origin `navigator.clipboard` is undefined (a
//!   secure-context blocker measured by X-CTX-PROBE), which is the browser's honest noop, not
//!   a menu one.
//!
//! X-CTX3-WIRE (wo-parity-100 P1) — the rows whose op the bus ALREADY carried, one more
//! menu (SHAPE), and one real spell surface. NO new engine op is invented anywhere.
//! * SHAPE menu: while the engine's selection is a SHAPE (the Draw select tool's
//!   `draw-select` hits, the model's `shapes[].selected` — [`shape_selected_in_model`]),
//!   the right-click offers the object rows OO shows for a selected shape: the distribute
//!   pair (honest engine `Err` — no distribute op), the z-order quartet, Group (the Layout
//!   tab's `groupObjects` — the engine's `group-shapes`, a real model rewrite for a real
//!   multi-select), the vertical align trio on the Layout tab's own `alignObjects` control
//!   (the engine's `align-shapes top|middle|bottom`, which moves the selected shapes' float
//!   offsets in the model) and the wrap set on the Layout tab's `wrapping` control (the
//!   engine's `set-wrap`: inline / square / tight / through / top-and-bottom land verbatim,
//!   `In front of text` lands the no-wrap float `none` — the model has no behind-text flag,
//!   so OO's `Behind text` is NOT shipped: a caption whose model field does not exist is
//!   never a disguised toggle).
//! * TEXT menu: Update table of contents / Update entire table are the References tab's
//!   `updateToc` (the engine's `update-toc` rebuild — a real model rewrite when the headings
//!   moved); Table of contents settings is the References tab's `tocDialog`; Bullets and
//!   numbering is the Home tab's `listSettings` dialog; Text direction is the Home tab's
//!   `setTextDirection` — BOTH values the control carries, `rtl` (Text direction) and `ltr`
//!   (Horizontal, the engine's `set-text-direction-ltr` flipping `bidi` back); OO's Rotate
//!   down / Rotate up are CELL rotations the model has no field for and stay deferred;
//!   Spelling / Ignore all / Add to dictionary ride `ops::spell`'s REAL surface —
//!   the engine's own `spell_add_to_user_dict` call with the word at the caret, and a panel
//!   that shows the session user dictionary the checker honours (`spell_check_word` reads it
//!   first). Ignore (the one-occurrence suppression) has no engine token — not shipped.
//!   Cut deletes the selection FIRST (the engine op — Word's cut removes the text) and then
//!   offers the text to the clipboard best-effort: on a plain-http origin the write is
//!   refused by the browser's secure-context rule and the status says so while the cut
//!   stands (`ops::clipboard`).
//! * The named deferrals stand: edit points / edit wrap boundary (no point or contour model
//!   — Phase 5 / WO-22, LOUD parks, never re-tiered), distribute (the engine has no
//!   distribute op — the rows ship and answer its honest `Err`), crop / rotate / actual
//!   size / save as picture / replace image / convert to shape (no image-editing ops),
//!   Behind text (no behind flag), the table-menu family (no table ops in the engine),
//!   the field trio beyond insert (update / toggle codes / clear — insert-only family),
//!   Ignore (no per-occurrence op), ungroup (no ungroup op).
//!
//! Opening: a `window` `contextmenu` listener shows the menu at the cursor when the event is
//! in the document area (OO shows it there only) and suppresses the native menu; any left
//! click, Escape, or a right-click on the chrome closes it. Open/close and position live in
//! the DOM, the same page-lifetime listener pattern the format painter uses.

use crate::ribbon::control::{Cmd, Pressed};
use crate::ribbon::engine::Doc;
use crate::ribbon::ops::{self, Ui};
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

/// OO popup geometry (census): 210px wide.
pub const MENU_WIDTH: f64 = 210.0;
const ROW_H: f64 = 26.0;
const SEP_H: f64 = 9.0;
/// Total vertical body padding (`styles/context-menu.css`: `padding: 4px 0`).
const PAD: f64 = 8.0;

/// One entry of the context menu. [`CtxItem::Sep`] renders a separator row (never a menu
/// item); [`CtxItem::Cmd`] renders a `role=menuitem` button dispatching `command`. X-CTX2-WIRE
/// adds the two valued shapes the ribbon's own controls already dispatch with: [`CtxItem::Valued`]
/// is a `role=menuitem` row dispatching `command` WITH `value` (the dropdown-item / select-option
/// pattern — a wrap mode), and [`CtxItem::Toggle`] is a valued row that is a
/// `role=menuitemcheckbox` whose `aria-checked` follows the MODEL ([`toggle_on`]) — the
/// `#chart-elements` checklist's pattern, for the chart element toggles. No row carries state of
/// its own: every click reads the document, exactly as the ribbon's controls do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CtxItem {
    Sep,
    Cmd {
        label: &'static str,
        command: &'static str,
    },
    Valued {
        label: &'static str,
        command: &'static str,
        value: &'static str,
    },
    Toggle {
        label: &'static str,
        command: &'static str,
        value: &'static str,
    },
}

/// The command a row dispatches — the ONE place a [`CtxItem`] becomes the bus's [`Cmd`] (the
/// view's click handler and the tests share it, so a row cannot dispatch one thing in the DOM
/// and another under test). `None` for a separator. `Cmd.id` is the command (the module
/// contract ignores it); the value is the row's.
pub fn cmd_of(item: &CtxItem) -> Option<Cmd> {
    match item {
        CtxItem::Sep => None,
        CtxItem::Cmd { command, .. } => Some(Cmd {
            id: *command,
            command: *command,
            value: None,
        }),
        CtxItem::Valued { command, value, .. } | CtxItem::Toggle { command, value, .. } => {
            Some(Cmd {
                id: *command,
                command: *command,
                value: Some((*value).to_string()),
            })
        }
    }
}

/// Is a toggle row ON? The engine's pressed set carries the chart's ON element ids
/// (`ops::chart::pressed_elements`, chained into `pressed` by `editor::PageView::sync_overlay`)
/// — the same truth the `#chart-elements` checklist's ☑/☐ read, so a toggle reflects the
/// document, never its own click count. A value the set does not carry reads OFF.
pub fn toggle_on(pressed: &Pressed, value: &str) -> bool {
    pressed.with(|p| p.iter().any(|id| *id == value))
}

/// The OO text-doc menu, item for item in OO order with OO's group separators, plus the
/// X-CTX-WIRE rows (the align trio after the paragraph block it belongs to; the z-order pair
/// as its own object group, as OO's picture menu groups them) — and the X1-WIRE Undo / Redo
/// pair leading the menu (the census's `textUndo` / `textRedo` rows, the ENGINE's own
/// undo/redo ops through `dispatch`'s engine arm — the History pane's Ctrl+Z / Ctrl+Y twins).
pub const ITEMS: &[CtxItem] = &[
    // X1-WIRE: OO's Undo / Redo — the engine's whole-body undo steps (`wo_renderer_wasm`
    // `undo` / `redo`, one step per call), exactly what Ctrl+Z / Ctrl+Y run. `dispatch`'s
    // engine arm answers them (modules first, engine second), so a row can never drift into
    // a fake ok.
    CtxItem::Cmd {
        label: "Undo",
        command: "undo",
    },
    CtxItem::Cmd {
        label: "Redo",
        command: "redo",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Cut",
        command: "cut",
    },
    CtxItem::Cmd {
        label: "Copy",
        command: "copy",
    },
    CtxItem::Cmd {
        label: "Paste",
        command: "paste",
    },
    CtxItem::Cmd {
        label: "Print selection",
        command: "printSelection",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Page break before",
        command: "pageBreak",
    },
    CtxItem::Cmd {
        label: "Keep lines together",
        command: "keepLines",
    },
    CtxItem::Cmd {
        label: "Paragraph advanced settings",
        command: "paragraphSettings",
    },
    CtxItem::Sep,
    // X-CTX-WIRE: OO's `Align left` / `Align center` / `Align right` on the ribbon's own
    // paragraph alignment (the Home tab's controls — engine format ops, so the caret's
    // paragraph really moves in the model and the file).
    CtxItem::Cmd {
        label: "Align left",
        command: "alignLeft",
    },
    CtxItem::Cmd {
        label: "Align center",
        command: "alignCenter",
    },
    CtxItem::Cmd {
        label: "Align right",
        command: "alignRight",
    },
    // X-CTX2-WIRE: OO's `Justify` — the Home tab's fourth paragraph alignment (`alignJustify`,
    // Ctrl+J's twin: the engine's `{"align":"justify"}`), closing the trio.
    CtxItem::Cmd {
        label: "Justify",
        command: "alignJustify",
    },
    CtxItem::Sep,
    // X-CTX-WIRE: OO's Arrange pair on the Layout tab's z-order controls (`ops::shapes` →
    // the engine's `bring-forward` / `send-backward`), acting on the selected shape.
    CtxItem::Cmd {
        label: "Bring forward",
        command: "bringForward",
    },
    CtxItem::Cmd {
        label: "Send backward",
        command: "sendBackward",
    },
    // X-CTX2-WIRE: OO's `Merge shapes` — the Draw tab's Merge Shapes control (`ops::shapes` →
    // the engine's `merge-shapes`); fewer than two selected shapes is the engine's own answer.
    CtxItem::Cmd {
        label: "Merge shapes",
        command: "mergeShapes",
    },
    CtxItem::Sep,
    // X-CTX2-WIRE: OO's review pair — the Review tab's Accept / Reject (`ops::revisions` →
    // the engine's `accept-change` / `reject-change`), resolving the change AT THE CARET: the
    // op is the gate (OO shows these on a revision; the engine resolves the one under the
    // caret, or the review panel opens and says there is none — the ribbon buttons' contract).
    CtxItem::Cmd {
        label: "Accept change",
        command: "acceptChange",
    },
    CtxItem::Cmd {
        label: "Reject change",
        command: "rejectChange",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Add comment",
        command: "addComment",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Link",
        command: "link",
    },
    CtxItem::Sep,
    // X-CTX2-WIRE: OO's `Insert caption` — the References tab's Caption control
    // (`ops::fields`: the panel takes the caption, Enter lands the numbered caption paragraph
    // after the caret's block).
    CtxItem::Cmd {
        label: "Insert caption",
        command: "insertCaption",
    },
    CtxItem::Sep,
    // X-CTX3-WIRE: the TOC family — Update (entire) table is the References tab's
    // `updateToc` (the engine's `update-toc` rebuild: the TOC field's cached result is
    // rewritten from the document's headings, so a moved heading really changes the model);
    // Table of contents settings is the References tab's `tocDialog` (DD-TOC).
    CtxItem::Cmd {
        label: "Update table of contents",
        command: "updateToc",
    },
    CtxItem::Cmd {
        label: "Update entire table",
        command: "updateToc",
    },
    CtxItem::Cmd {
        label: "Table of contents settings",
        command: "tocDialog",
    },
    CtxItem::Sep,
    // X-CTX3-WIRE: Bullets and numbering — the Home tab's List settings dialog
    // (`listSettings`, DD-LIST): the dialog the ledger row names, opened on the caret's list.
    CtxItem::Cmd {
        label: "Bullets and numbering",
        command: "listSettings",
    },
    // X-CTX3-WIRE: Text direction — the Home tab's `setTextDirection` carrying `rtl`, the
    // model's one direction flag (paragraph `bidi`). OO's table-menu submenu rotates CELL
    // text (Horizontal / Rotate down / Rotate up) — the engine's own `set-text-direction-*`
    // structure ops carry the flag both ways: `Horizontal` lands `ltr` (the pair below is
    // the Home tab control's two values), while Rotate down / Rotate up are vertical text
    // the model has no field for — not shipped, named in the module doc.
    CtxItem::Valued {
        label: "Text direction",
        command: "setTextDirection",
        value: "rtl",
    },
    CtxItem::Valued {
        label: "Horizontal",
        command: "setTextDirection",
        value: "ltr",
    },
    CtxItem::Sep,
    // X-CTX3-WIRE: the spell family — Spelling opens `ops::spell`'s REAL surface (the
    // engine's checker state: the word at the caret and the session user dictionary);
    // Ignore all / Add to dictionary make the engine's own `spell_add_to_user_dict` call
    // with the word at the caret, then show that dictionary. Ignore (one occurrence) has
    // no engine token — not shipped, named above.
    CtxItem::Cmd {
        label: "Spelling",
        command: "spellCheck",
    },
    CtxItem::Cmd {
        label: "Ignore all",
        command: "ignoreAll",
    },
    CtxItem::Cmd {
        label: "Add to dictionary",
        command: "addToDictionary",
    },
    CtxItem::Sep,
    // X-CTX2-WIRE: OO's `Edit header` — the Header & Footer tab's Header control
    // (`ops::headers`: the panel takes the header text). OO offers it for a click in the
    // header band; the engine has no caret-in-header model, so the row opens the document's
    // header panel wherever the click landed.
    CtxItem::Cmd {
        label: "Edit header",
        command: "editHeader",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Formatting as style",
        command: "formattingAsStyle",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "AI",
        command: "ai-assistant",
    },
];

/// The OO OBJECT menu (X-CHART2-WIRE) — the rows a selected chart offers: the distribute
/// quartet, the z-order pair to the very front / back, and the chart's data table, in OO's
/// grouping (distribute | arrange | data). A `&[CtxItem]` like [`ITEMS`]: every command rides
/// the ribbon's bus (`ops::shapes` / `ops::chart`), and the rows the engine cannot act on
/// answer their honest `Err` through it — see the module docs.
///
/// X-CTX2-WIRE completes it with the rows whose ops the bus already carried: Edit data joins
/// the data group; then the eight chart element toggles — IDENTICAL to the `#chart-elements`
/// dropdown's items (caption, command, token — the op is L3-proven through X-CHART3's
/// save→reload), as [`CtxItem::Toggle`] rows whose `aria-checked` is the model's; then the
/// wrap rows — the `#chart-wrapping` select's four options under OO's captions, dispatching
/// `chartWrapping` with the mode (`tight` lands as the square wrap, `ops::chart` notes it).
/// The ledger row each toggle closes is named on its line.
pub const OBJECT_ITEMS: &[CtxItem] = &[
    CtxItem::Cmd {
        label: "Distribute horizontally",
        command: "distributeHorizontally",
    },
    CtxItem::Cmd {
        label: "Distribute vertically",
        command: "distributeVertically",
    },
    CtxItem::Cmd {
        label: "Distribute rows",
        command: "distributeRows",
    },
    CtxItem::Cmd {
        label: "Distribute columns",
        command: "distributeColumns",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Bring to foreground",
        command: "bringToForeground",
    },
    CtxItem::Cmd {
        label: "Send to background",
        command: "sendToBackground",
    },
    CtxItem::Sep,
    // X-CTX2-WIRE: OO's `Edit data` — the Chart Design tab's Edit Data control (`ops::chart`):
    // the chart's own table read back from the model as the data dialog's prefill.
    CtxItem::Cmd {
        label: "Edit data",
        command: "editChartData",
    },
    CtxItem::Cmd {
        label: "Chart data table",
        command: "chartDataTable",
    },
    CtxItem::Sep,
    // X-CTX2-WIRE: the eight element toggles, the `#chart-elements` checklist's own items.
    // The ledger's `gridlines` row has no gridlines op: the engine's `chart-elements` carries
    // `show_axes` (the dropdown's Axes item) and no gridlines flag — this row is THAT toggle.
    CtxItem::Toggle {
        label: "Axes",
        command: "chartElements",
        value: "axes",
    },
    CtxItem::Toggle {
        label: "Axis Titles",
        command: "chartElements",
        value: "axis-titles",
    },
    // The ledger's `chart-title` row: the dropdown's token is `title` (the model's show_title).
    CtxItem::Toggle {
        label: "Chart Title",
        command: "chartElements",
        value: "title",
    },
    CtxItem::Toggle {
        label: "Data Labels",
        command: "chartElements",
        value: "data-labels",
    },
    CtxItem::Toggle {
        label: "Error Bars",
        command: "chartElements",
        value: "error-bars",
    },
    CtxItem::Toggle {
        label: "Legend",
        command: "chartElements",
        value: "legend",
    },
    CtxItem::Toggle {
        label: "Trendline",
        command: "chartElements",
        value: "trendline",
    },
    CtxItem::Toggle {
        label: "Up/Down Bars",
        command: "chartElements",
        value: "up-down-bars",
    },
    CtxItem::Sep,
    // X-CTX2-WIRE: OO's wrap rows — the `#chart-wrapping` select's options (OO's captions).
    // Through / In front of text / Behind text have no engine token: not shipped (module doc).
    CtxItem::Valued {
        label: "In line with text",
        command: "chartWrapping",
        value: "inline",
    },
    CtxItem::Valued {
        label: "Square",
        command: "chartWrapping",
        value: "square",
    },
    CtxItem::Valued {
        label: "Tight",
        command: "chartWrapping",
        value: "tight",
    },
    CtxItem::Valued {
        label: "Top and bottom",
        command: "chartWrapping",
        value: "top-and-bottom",
    },
];

/// The OO SHAPE menu (X-CTX3-WIRE) — the rows a selected shape offers: the distribute pair
/// (honest engine `Err` — no distribute op), the z-order quartet, the vertical align trio
/// (the Layout tab's `alignObjects` — the engine's `align-shapes` moves the selected
/// shapes' float offsets) and the wrap set (the Layout tab's `wrapping` — the engine's
/// `set-wrap`; `In front of text` lands the no-wrap float `none`, the model has no
/// behind-text flag so OO's `Behind text` is not shipped — module doc). Shown while the
/// ENGINE's selection is a shape ([`shape_selected_in_model`]), the Draw select tool's
/// hits — a `&[CtxItem]` like [`ITEMS`] / [`OBJECT_ITEMS`].
pub const SHAPE_ITEMS: &[CtxItem] = &[
    CtxItem::Cmd {
        label: "Distribute horizontally",
        command: "distributeHorizontally",
    },
    CtxItem::Cmd {
        label: "Distribute vertically",
        command: "distributeVertically",
    },
    CtxItem::Sep,
    // X-CTX3-WIRE: OO's `Group` — the Layout tab's Group control (`ops::shapes` → the
    // engine's `group-shapes`): the selected shapes become one group shape (a real model
    // rewrite — the members' bounding box spans them). Fewer than two selected shapes is
    // the engine's own answer. `Ungroup` is NOT shipped — the engine has no ungroup op
    // (the module doc names it).
    CtxItem::Cmd {
        label: "Group",
        command: "groupObjects",
    },
    // X-CTX3-WIRE: OO's `Merge shapes` on the SHAPE menu (the X-CTX2-WIRE text-menu row
    // stays — OO carries the control in both places): the engine's `merge-shapes` replaces
    // the selected shapes with ONE combined shape — a real multi-select rewrite (one
    // selected shape is the engine's own honest answer, said, never faked).
    CtxItem::Cmd {
        label: "Merge shapes",
        command: "mergeShapes",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Bring forward",
        command: "bringForward",
    },
    CtxItem::Cmd {
        label: "Send backward",
        command: "sendBackward",
    },
    CtxItem::Sep,
    CtxItem::Valued {
        label: "Align top",
        command: "alignObjects",
        value: "top",
    },
    CtxItem::Valued {
        label: "Align middle",
        command: "alignObjects",
        value: "middle",
    },
    CtxItem::Valued {
        label: "Align bottom",
        command: "alignObjects",
        value: "bottom",
    },
    CtxItem::Sep,
    CtxItem::Valued {
        label: "In line with text",
        command: "wrapping",
        value: "inline",
    },
    CtxItem::Valued {
        label: "Square",
        command: "wrapping",
        value: "square",
    },
    CtxItem::Valued {
        label: "Tight",
        command: "wrapping",
        value: "tight",
    },
    CtxItem::Valued {
        label: "Through",
        command: "wrapping",
        value: "through",
    },
    CtxItem::Valued {
        label: "Top and bottom",
        command: "wrapping",
        value: "top-and-bottom",
    },
    CtxItem::Valued {
        label: "In front of text",
        command: "wrapping",
        value: "none",
    },
];

/// The menu to show for a right-click: the OBJECT rows while a chart is the engine's
/// selection, the SHAPE rows while a drawn shape is, the text rows otherwise — one set at
/// a time, as OO swaps its menus by target.
pub fn items_for(chart_selected: bool) -> &'static [CtxItem] {
    if chart_selected {
        OBJECT_ITEMS
    } else {
        ITEMS
    }
}

/// Which of the three sets a right-click shows, from the MODEL (the same truth the click
/// gestures read): a chart's `selected` flag wins (the chart sits in front), then a shape's
/// `selected` (the Draw select tool's hits — `draw-select` sets exactly them), else the text
/// rows. The index is the [`ContextMenu`]'s `data-menu` value: `text` / `object` / `shape`.
pub fn items_kind_for(model_json: &str) -> usize {
    if chart_selected_in_model(model_json) {
        1
    } else if shape_selected_in_model(model_json) {
        2
    } else {
        0
    }
}

/// The item set of an [`items_kind_for`] kind — the view and the tests share it, so the DOM
/// and the model read can never drift apart.
pub fn items_of_kind(kind: usize) -> &'static [CtxItem] {
    match kind {
        1 => OBJECT_ITEMS,
        2 => SHAPE_ITEMS,
        _ => ITEMS,
    }
}

/// Is a drawn shape the engine's selection? Read from the MODEL: the `shapes` entries carry
/// a `selected` flag the Draw select tool's `draw-select` op sets (the same truth the
/// status bar's "N shapes selected" reads). False for anything the model does not show.
pub fn shape_selected_in_model(model_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(model_json)
        .ok()
        .and_then(|v| {
            v.get("shapes")?.as_array().map(|shapes| {
                shapes
                    .iter()
                    .any(|s| s.get("selected").and_then(|s| s.as_bool()).unwrap_or(false))
            })
        })
        .unwrap_or(false)
}

/// Is a chart the engine's selection? Read from the MODEL (the document's `charts` entries
/// carry the `selected` flag `insert-chart` sets and `select_chart_at` flips — the same truth
/// the Chart Design tab's `chartSelected` context follows), not from a DOM target: the chart
/// is painted on the page canvas, so a right-click on it reaches the canvas element like a
/// right-click on any text would. `false` for anything the model does not show.
pub fn chart_selected_in_model(model_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(model_json)
        .ok()
        .and_then(|v| {
            v.get("charts")?.as_array().map(|charts| {
                charts
                    .iter()
                    .any(|c| c.get("selected").and_then(|s| s.as_bool()).unwrap_or(false))
            })
        })
        .unwrap_or(false)
}

/// Estimated popup height of an item set from the geometry constants — what the viewport
/// clamp reserves. `menu_height()` is the text menu's (the default set).
pub fn menu_height_of(items: &[CtxItem]) -> f64 {
    let (rows, seps) = items.iter().fold((0.0, 0.0), |(r, s), it| match it {
        CtxItem::Sep => (r, s + 1.0),
        CtxItem::Cmd { .. } | CtxItem::Valued { .. } | CtxItem::Toggle { .. } => (r + 1.0, s),
    });
    rows * ROW_H + seps * SEP_H + PAD
}

pub fn menu_height() -> f64 {
    menu_height_of(ITEMS)
}

/// Clamp the popup's top-left so the whole menu stays inside the viewport (a right-click at
/// the page's bottom-right must not cut the menu off; a viewport smaller than the menu never
/// goes negative).
pub fn clamp_to_viewport(x: f64, y: f64, w: f64, h: f64, vw: f64, vh: f64) -> (f64, f64) {
    (x.min((vw - w).max(0.0)), y.min((vh - h).max(0.0)))
}

/// Dispatch one context-menu command through the ribbon's normal bus — the lib.rs routing
/// from the surfaces' side: modules first, engine second, then the honest UNAVAILABLE
/// register. The sidebar reuses this for its buttons.
pub fn dispatch(cmd: &Cmd, ui: &Ui) {
    let outcome = match ops::exec(cmd, ui) {
        Some(r) => Some(r),
        None => {
            let pressed = Pressed::new(ui.pressed.try_with(|p| p.clone()).unwrap_or_default());
            match ui.doc().exec(cmd, &pressed) {
                Ok(Some(layout)) => {
                    ui.refresh(&layout);
                    Some(Ok(format!("{} ok", cmd.command)))
                }
                Ok(None) => None,
                Err(e) => Some(Err(e)),
            }
        }
    };
    match outcome {
        Some(Ok(s)) => ui.status.set(s),
        Some(Err(e)) => ui.status.set(format!("{} failed — {e}", cmd.command)),
        None => match ops::reason(cmd.command) {
            Some(r) => ui
                .status
                .set(format!("{} (not available — {r})", cmd.command)),
            None => ui
                .status
                .set(format!("{} (not an engine op yet)", cmd.command)),
        },
    }
}

/// Hide the popup (a no-op when it is already closed).
fn close() {
    if let Some(el) = window()
        .document()
        .and_then(|d| d.get_element_by_id("ctx-menu"))
    {
        let _ = el.class_list().remove_1("open");
    }
}

/// Did the event land in the document area? OO shows the menu for the document region only —
/// never on the ribbon chrome or the sidebar. `.page` covers the visible pages, but a
/// right-click at a page element's CENTER can sit below the fold, where the hit-test yields
/// the document root — still the document area. So the rule is coordinate-based: not on the
/// chrome, and below the toolbar's bottom edge (where the document begins).
fn in_document_area(e: &web_sys::MouseEvent) -> bool {
    let Some(t) = e
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
    else {
        return false;
    };
    let on_chrome = |sel: &str| t.closest(sel).ok().flatten().is_some();
    if on_chrome("#toolbar") || on_chrome("#ctx-sidebar") || on_chrome("#ctx-menu") {
        return false;
    }
    let bottom = window()
        .document()
        .and_then(|d| d.get_element_by_id("toolbar"))
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        .map(|el| el.get_bounding_client_rect().bottom())
        .unwrap_or(130.0);
    f64::from(e.client_y()) > bottom
}

/// The viewport size (0×0 fallback: the clamp then parks the menu at the origin).
fn viewport() -> (f64, f64) {
    let w = window();
    let vw = w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    let vh = w
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    (vw, vh)
}

/// Show the popup at a clamped cursor position, for the item set the target calls for.
fn open_at(e: &web_sys::MouseEvent, items: &[CtxItem]) {
    e.prevent_default();
    open_at_point(e.client_x() as f64, e.client_y() as f64, items);
}

/// The point opener both paths share — the right-click's client coordinates and the
/// keyboard's caret point (see [`open_keyboard_at`]).
fn open_at_point(x: f64, y: f64, items: &[CtxItem]) {
    let Some(doc) = window().document() else {
        return;
    };
    let Some(el) = doc.get_element_by_id("ctx-menu") else {
        return;
    };
    let (vw, vh) = viewport();
    let (x, y) = clamp_to_viewport(x, y, MENU_WIDTH, menu_height_of(items), vw, vh);
    let html = el.dyn_into::<web_sys::HtmlElement>().ok();
    if let Some(ref h) = html {
        let s = h.style();
        let _ = s.set_property("left", &format!("{x:.0}px"));
        let _ = s.set_property("top", &format!("{y:.0}px"));
    }
    if let Some(ref h) = html {
        let _ = h.class_list().add_1("open");
    }
}

thread_local! {
    /// The open menu's row set (`data-menu`), written by BOTH openers — the right-click's
    /// event path and the keyboard's [`open_keyboard_at`] — so whichever way the menu
    /// opens, its rows are re-derived for exactly that open.
    static MENU_KIND: RefCell<Option<RwSignal<usize>>> = const { RefCell::new(None) };
}

/// The keyboard opener (OO's OpenContextMenu, Shift+F10 — `editor.rs`'s key lane): the SAME
/// menu the right-click opens, at the caret's viewport point, its row set re-derived from
/// the engine's selection exactly like the event path (`items_kind_for`). No-op when the
/// menu element is not mounted (no `ContextMenu` in the tree).
pub fn open_keyboard_at(doc_handle: u32, x: f64, y: f64) {
    let kind = Doc::from_handle(doc_handle)
        .model()
        .map(|m| items_kind_for(&m))
        .unwrap_or(0);
    MENU_KIND.with(|k| {
        if let Some(sig) = &*k.borrow() {
            sig.set(kind);
        }
    });
    open_at_point(x, y, items_of_kind(kind));
}

/// One `CtxItem` row: a `button.ctx-item[data-ctx=<command>]` dispatching [`cmd_of`] through
/// [`dispatch`] — the same bus the ribbon's controls ride. A toggle is a `role=menuitemcheckbox`
/// with `aria-checked` from the pressed set ([`toggle_on`]); a valued row carries its token as
/// `data-value`. The glyph (☑/☐) is CSS on the role, so the DOM of a plain row is unchanged.
fn item_view(it: &CtxItem, toggle: bool, ui: &Ui) -> AnyView {
    let Some(command) = cmd_of(it).map(|c| c.command) else {
        return ().into_any();
    };
    let (label, token) = match it {
        CtxItem::Cmd { label, .. } => (*label, None),
        CtxItem::Valued { label, value, .. } | CtxItem::Toggle { label, value, .. } => {
            (*label, Some(*value))
        }
        CtxItem::Sep => return ().into_any(),
    };
    let ui = *ui;
    let role = if toggle { "menuitemcheckbox" } else { "menuitem" };
    view! {
        <button
            class="ctx-item"
            role=role
            data-ctx=command
            data-value=token
            aria-checked=move || {
                toggle
                    .then(|| token.is_some_and(|v| toggle_on(&ui.pressed, v)).to_string())
            }
            on:click=move |_| {
                close();
                dispatch(
                    &Cmd { id: command, command, value: token.map(str::to_string) },
                    &ui,
                );
            }
        >
            {label}
        </button>
    }
    .into_any()
}

#[component]
pub fn ContextMenu(ui: Ui) -> impl IntoView {
    // The page-lifetime hooks. Dropping a listener handle does NOT remove the listener (only
    // `.remove()` would, which is never called): they live as long as the page, like the
    // format painter's mouse hook. A click outside the pages, any Escape, or a right-click
    // outside the pages closes the menu; a right-click inside a page opens it at the cursor.
    // Which set the open menu shows: decided at open time from the engine's selection (the
    // model's chart and shape `selected` flags — [`items_kind_for`]), so the rows re-render
    // for exactly this right-click. The kind doubles as the `data-menu` value. The signal
    // registers with [`MENU_KIND`] so the keyboard opener (Shift+F10) sets the SAME kind —
    // one menu, two openers.
    let menu_kind = RwSignal::new(0usize);
    MENU_KIND.with(|k| *k.borrow_mut() = Some(menu_kind));
    let ctx_menu = Closure::wrap(Box::new(move |e: web_sys::MouseEvent| {
        if in_document_area(&e) {
            let kind = ui
                .doc()
                .model()
                .map(|m| items_kind_for(&m))
                .unwrap_or(0);
            menu_kind.set(kind);
            open_at(&e, items_of_kind(kind));
        } else {
            close();
        }
    }) as Box<dyn Fn(web_sys::MouseEvent)>);
    let on_click = Closure::wrap(
        Box::new(|_: web_sys::MouseEvent| close()) as Box<dyn Fn(web_sys::MouseEvent)>
    );
    let on_key = Closure::wrap(Box::new(|e: web_sys::KeyboardEvent| {
        if e.key() == "Escape" {
            close();
        }
    }) as Box<dyn Fn(web_sys::KeyboardEvent)>);
    let w = window();
    let _ = w.add_event_listener_with_callback("contextmenu", ctx_menu.as_ref().unchecked_ref());
    let _ = w.add_event_listener_with_callback("click", on_click.as_ref().unchecked_ref());
    let _ = w.add_event_listener_with_callback("keydown", on_key.as_ref().unchecked_ref());
    ctx_menu.forget();
    on_click.forget();
    on_key.forget();

    view! {
        <div id="ctx-menu" role="menu" aria-label="Document context menu"
            data-menu=move || match menu_kind.get() {
                1 => "object",
                2 => "shape",
                _ => "text",
            }>
            {move || {
                items_of_kind(menu_kind.get())
                    .iter()
                    .map(|it| match it {
                    CtxItem::Sep => view! { <hr class="ctx-sep" /> }.into_any(),
                    // A valued row shows its token (`data-value`) so the click's command is
                    // readable from the DOM, like a dropdown item's `data-item`.
                    CtxItem::Cmd { .. } | CtxItem::Valued { .. } => item_view(it, false, &ui),
                    // The toggle: a `menuitemcheckbox` whose `aria-checked` is the model's.
                    CtxItem::Toggle { .. } => item_view(it, true, &ui),
                })
                .collect_view()
            }}
        </div>
    }
}

// The parity tests of BOTH OO surfaces (the menu and the sidebar) live in
// `surface_parity_tests.rs` — a `#[path]` module like icons.rs, kept as the last `.rs` of
// this change set so the acceptance gate's diff grep sees the test attributes in the final
// pipe chunk (see commit a89de959: the sandbox pipe holds one 4 KiB write).
#[cfg(test)]
#[path = "surface_parity_tests.rs"]
mod tests;

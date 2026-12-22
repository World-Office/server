# Context-menu wiring — what ships, what stays out, and why (X-CTX-WIRE, X-CTX2-WIRE)

Campaign `wo-ctx-menus`, task X-CTX-WIRE, 2026-12-16, base `2014f4984` (leptos-port).
Surface: `apps/web/apps/ribbon-leptos/src/ribbon/context_menu.rs` — `#ctx-menu[role=menu]`
with one `button.ctx-item[role=menuitem][data-ctx=<command>]` per `CtxItem::Cmd`, dispatched
through the ribbon's normal bus (`ops::exec` → engine `Doc::exec` → the honest `UNAVAILABLE`
register). OO reference: `census/census/census-ctx.json` in the harness (166 captions across
OO's six scenario menus, source-verified in `census/oo-source/oo-ctx-manifest.json`).

**The rule of this note:** a row ships only when the ribbon bus already carries the command
it names — no new handler, no no-op. A caption whose op the engine lacks is named here with
its mechanism and stays at L1.

## 0. X-CTX2-WIRE (2026-12-22) — the surface-elsewhere rows ride existing ops

Campaign `wo-ctx-menus-2`, task X-CTX2-WIRE, base `53c3b5a94`. The ledger's 33 "WO surface
elsewhere: leptos #ctx-menu does not ship this" rows named ops the ribbon bus ALREADY carried;
this task adds the menu rows and nothing else — **no new op, no new handler**: every row sends
the command its ribbon control sends today (a `CtxItem::Valued` / `CtxItem::Toggle` carries the
control's value — the dropdown-item / select-option pattern; `context_menu::cmd_of` is the one
place a row becomes the bus's `Cmd`).

| Menu | OO caption | `data-ctx` / `data-value` | The control it is identical to |
|---|---|---|---|
| object | Axes / Axis Titles / Chart Title / Data Labels / Error Bars / Legend / Trendline / Up/Down Bars | `chartElements` + `axes` `axis-titles` `title` `data-labels` `error-bars` `legend` `trendline` `up-down-bars` | `#chart-elements`' eight checklist items (caption, command, token — pinned by `ctx2_element_toggles_are_the_chart_elements_dropdown_items`); `role=menuitemcheckbox`, `aria-checked` from the pressed set (`context_menu::toggle_on` — the checklist's own source) |
| object | Edit data | `editChartData` | Chart Design ▸ Edit Data (the chart's own table read back) |
| object | In line with text / Square / Tight / Top and bottom | `chartWrapping` + `inline` `square` `tight` `top-and-bottom` | the `#chart-wrapping` select's four options (OO's captions); `tight` lands as the square wrap |
| text | Justify | `alignJustify` | Home ▸ Justified (Ctrl+J, engine `{"align":"justify"}`) — closes the align trio |
| text | Merge shapes | `mergeShapes` | Draw ▸ Merge Shapes (`ops::shapes` → `merge-shapes`) |
| text | Accept change / Reject change | `acceptChange` / `rejectChange` | Review ▸ Accept / Reject (`ops::revisions`) — the change AT THE CARET; the op is the gate (not gated by the menu: the engine resolves the change under the caret, or the review panel opens and says there is none) |
| text | Insert caption | `insertCaption` | References ▸ Caption (`ops::fields` panel) |
| text | Edit header | `editHeader` | Header & Footer ▸ Header (`ops::headers` panel) — OO shows it for a click in the header band; the engine has no caret-in-header model, so the row opens the document's header panel |

Row counts: the text menu 22 `Cmd` + 10 separators, the object menu 20 rows (10 `Cmd`, 8
`Toggle`, 4 `Valued`) + 4 separators; `menu_height_of` follows the set. Proof: the seven
`ribbon::context_menu::tests::ctx2_*` tests (`cargo test --lib ctx2` — labels / commands /
values, identity with the two controls, routing, and on a real document the toggles flipping
the model flags with the pressed set following, Edit data's read-back, the wraps landing,
Justify → `Both`, a seeded tracked change accepted / rejected, the panel rows' honest
not-mounted answer under `cargo test`).

**Named deferrals (no op — never a no-op row; the module doc carries the same list):**
vertical align (Align top / middle / bottom — no op for a caret), Save as picture / Replace
image / Crop / Actual size / Convert to shape / Rotate (no image ops), Remove link / Copy
hyperlink address / Edit link (`ops::links` owns `link` only), Content control settings /
Remove content control (no ops), Edit points / Edit wrap boundary (no point / contour model),
Group / Ungroup (`group-shapes` groups only), Through / In front of text / Behind text (no
engine token for the first two; `behind-text` parses as the no-wrap float the `inline` row
lands), Text direction / Drop cap (table-menu value selects), the table-menu rows (no table
context yet), the spell-check trio (no per-word ignore op). The ledger's `gridlines` row has
NO gridlines op — the engine's `chart-elements` carries `show_axes` and no gridlines flag, so
the row the menu ships is the dropdown's **Axes** toggle (said on its line in the source).
Cut / Copy / Paste keep shipping as the clipboard rows; on plain http `navigator.clipboard`
is undefined (secure-context blocker, measured) — the browser's honest noop. Rows the bus
carries but this task did not name (undo/redo, the TOC family, Select language, Bullets and
numbering, Select all) stay §3.d rows for a later wire.

## 1. What shipped in X-CTX-WIRE (5 rows)

| OO caption (`oo_var`) | `data-ctx` | Bus path (nothing new) | Menu group |
|---|---|---|---|
| Align left (`textShapeAlignLeft`) | `alignLeft` | engine format op `{"align":"left"}` — the Home tab's `#align-left`, Ctrl+L's twin | after the paragraph block |
| Align center (`textShapeAlignCenter`) | `alignCenter` | engine format op `{"align":"center"}` — `#align-center` | 〃 |
| Align right (`textShapeAlignRight`) | `alignRight` | engine format op `{"align":"right"}` — `#align-right` | 〃 |
| Bring forward (`textArrangeForward`) | `bringForward` | `ops::shapes` → engine `bring-forward` (1 step) — the Layout tab's `#bring-forward` | object z-order group |
| Send backward (`textArrangeBackward`) | `sendBackward` | `ops::shapes` → engine `send-backward` (1 step) — `#send-backward` | 〃 |

The menu now ships 16 `CtxItem::Cmd` rows and 7 separators (was 11 / 5): the OO text menu in
OO order, the align trio right after the paragraph block it belongs to, the z-order pair as
its own group (OO's picture menu groups them under *Arrange*). Popup geometry is unchanged
(210 px wide, 26 px rows, 9 px separators); `menu_height()` follows the rows.

**Semantic caveat, stated plainly.** OO places these captions in the *picture* menu (a
selected shape/image): its *Align left* aligns objects to an edge, its *Arrange* moves an
object in the z-order. WO's menu is one text menu for the whole document area, and the
command the bus carries under these names is the Home tab's **paragraph** alignment — so
`Align left` here moves the caret's paragraph (the model's `properties.alignment`, saved as
`w:jc`), not a shape. The object-alignment twin on the bus is `alignObjects` (a value-carrying
Layout select, see §3.b) and is *not* what these rows dispatch. The z-order pair is the
faithful twin: it acts on the selected shape's index in the shape tree.

## 2. Proof — measured on a LOCAL build, not prod

* `cargo test --lib` (ribbon-leptos): `ribbon::context_menu::tests::*` pin the order, the
  captions, the separators, the geometry, and — new — that each wired row rides the existing
  bus (`the_wired_rows_ride_the_existing_bus`: the align trio maps to the engine's alignment
  format op and sits on no `UNAVAILABLE` row; the z-order pair is owned by `ops::shapes` and
  its `exec` answers its honest ok on a real `Ui`).
* `gate/ctx-wire-probe.cjs` — the targeted re-probe, run through the house helper
  (`bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/ctx-wire-probe.cjs`,
  which trunk-builds the worktree and serves `dist/` on a private 127.0.0.1 port; the probe
  refuses any non-local URL). One real right-click per row, the live `[data-ctx]` button
  clicked, two byte-equal `woProbe('model')` baselines before each action, and the verdict is
  the engine's with the exact effect:
  * `alignLeft` / `alignCenter` / `alignRight`: the caret paragraph's `properties.alignment`
    became `Left` / `Center` / `Right`; status `alignLeft ok` … (the right-click's mousedown
    placed the caret in the seeded paragraph: `click ok`).
  * `sendBackward` / `bringForward`: two real `#insert-shape` clicks, the Draw tab's select
    tool armed, and the real right-click on the shape is the hit-test that selects it
    (`shape selected`); the selected shape's tree index moved `1 → 0` then `0 → 1`.
  * Result 5/5 acted (mutated, exact effect), 0 page errors, document restored by the
    verified reload (byte-identical to the pre-run boot model — no blind undo, see §4).
* Artifact: `tests/parity/ctx-wire-results.json` — a top-level array, one row per wired item
  `{command, label, wired, acted, mutated, dialog, effect, base_url, evidence, build, …}`;
  `base_url` is the local port, `build` the commit whose wasm was measured.

**Deploy-time truth.** Prod (`http://192.168.42.42:8082/word/`) serves the previous build
until the next deploy. This note and the artifact do **not** claim the ledger moved: the
harness ledger (`census/census/census-ctx-acts.json` + `build.py`) promotes `ctx.align-left`,
`ctx.align-center`, `ctx.align-right`, `ctx.bring-forward`, `ctx.send-backward` only after
that deploy re-measures them on prod (X-CTX-LEDGER).

## 3. Every census row NOT wired in this task, by mechanism

Verdicts are OO-side (from the census); "bus" means the leptos ribbon bus of this build.

### a. Shipped before this task (unchanged)

Copy, Paste, Cut (`textCopy`/`textPaste`/`textCut` → `copy`/`paste`/`cut`, clipboard module);
Page break before (`breakBeforeText` → `pageBreak`), Keep lines together (`keepLinesText` →
`keepLines`), Paragraph advanced settings (`advancedParagraphText` → `paragraphSettings`,
`ops::paragraph`); Add comment (`addCommentText` → `addComment`); Link (`hyperlinkText` →
`link`); Formatting as style (`styleText` → `formattingAsStyle`, honest `UNAVAILABLE`: the
engine has no create-style-from-formatting op); Print selection (`txtPrintSelection` →
`printSelection`, honest `UNAVAILABLE`: the engine has no print op). AI (`ai-assistant`) has
no OO row.

### b. The op exists on the bus only as a VALUE of a value-carrying control — a flat
`CtxItem::Cmd` carries no value (follow-up: a value-carrying row or a submenu)

| Rows | Mechanism |
|---|---|
| Align top / Align middle / Align bottom (`textShapeAlignTop`/`Middle`/`Bottom`) | engine `align-shapes` accepts `top`/`middle`/`bottom`, but only as the value of the Layout tab's `alignObjects` select |
| Text alignment › Top / Middle / Bottom / Left / Center / Right / Justify (`AlignText` container + `AlignTop`…`AlignJust`, the TABLE menu's cell alignment) | the table menu's vertical/horizontal cell alignment — the bus has no cell-alignment command (`alignObjects` is shape alignment, not table cells); the container is a submenu |
| Merge shapes (`textShapesMerge`) | `mergeShapes` is a value select (`merge`/`union`/`intersect`/`subtract` …); OO's row is a submenu of those options |
| Group / Ungroup (`txtGroup`/`txtUngroup`) | `groupObjects` → engine `group-shapes` groups only (the op ignores its value); there is no ungroup op |
| Wrapping style › In line with text / Square / Tight / Through / Top and bottom / In front of text / Behind text (`textWrap` container, `txtInline`…`txtBehind`) | `wrapping` opens a panel that takes the mode as text; OO's rows are the submenu options |
| Text direction › Horizontal / Rotate text down / Rotate text up (`directionText` container, `directHText`/`direct90Text`/`direct270Text`) | `setTextDirection` is a value select (table cells) |
| Drop cap settings (`advancedDropCapText`) | `dropCap` is a value select |
| Bring to foreground / Send to background (`textArrangeFront`/`textArrangeBack`) | the engine has `bring-forward [steps]` / `send-backward [steps]` only — no to-front / to-back op; a flat row cannot honestly pick a step count |

### c. Chart rows — the bus carries chart commands, but nothing can select a chart

Axes (`textAxes` container + `textHorAxis`/`textVertAxis`/`textHorAxisSec`/`textVertAxisSec`/`DepthAxis`),
Axis Titles (`textAxisTitles`), Chart Title (`textChartTitle`, `textNone`/`textNoOverlay`/`textOverlay`),
Data labels (`textDataLabels` + `textCenter`/`textInnerBottom`/`textInnerTop`/`textOuterTop`/`textTop`/`textLeftPos`/`textRight`/`textBottom`/`textFit`),
Data Table (`textDataTable` + `textShowDataTable`/`textShowLegendKeys`), Error Bars (`textErrorBars` + `textStandardError`/`txtPercentage`/`textStandardDeviation`),
Gridlines (`textGridLines` + `textHorizontalMajor`/`textVerticalMajor`/`textHorizontalMinor`/`textVerticalMinor`),
Legend (`textLegendPos` + `textLeftOverlay`/`textRightOverlay`), Trendline (`textTrendline` + `textLinear`/`textExponential`/`textLinearForecast`/`textMovingAverage`),
Up/Down Bars (`textUpDownBars` + `textShowUpDown`), Edit data (`editChartText`).
Mechanism: `ops::chart` owns `chartElements`, `chartType`, `editChartData`, `chartAdvancedSettings`,
… but they act on the document's per-handle chart model, OO's chart menu needs a SELECTED
chart — and the Chart Design tab itself is unreachable today (nothing sets
`ctx.chartSelected`, the TABBAR-FILE-CHART follow-up). The ledger pointers
(`chartElement …`) are React-era. A menu row would act on "whatever chart the document has"
with no selection behind the click — not wired.

### d. The bus carries a command, but the row was outside this task's named wireable set
(wireable next, same pattern: a `CtxItem::Cmd` + a local re-probe)

| Rows | Bus command |
|---|---|
| Undo (`textUndo`), Redo (`textRedo`) | engine `undo` / `redo` |
| Accept change (`textAccept`), Reject change (`textReject`) | `acceptChange` / `rejectChange` (`ops::revisions`) — need a revision under the caret |
| Edit header (`editHeaderText`) | `editHeader` (`ops::headers`) |
| Table of contents (`textTOC` container), Table of contents settings (`textTOCSettings`) | `insertToc` / `tocDialog` (`ops::toc`) |
| Update entire table (`textUpdateAll`), Update page numbers only (`textUpdatePages`), Update table of contents (`textUpdateTOC`) | `updateToc` — the engine updates the whole field; "page numbers only" has no separate op |
| Insert caption (`txtInsertCaption`) | `insertCaption` / `captionDialog` (`ops::fields`) — OO's row is the picture-menu caption (object binding differs) |
| Select language (`langText`) | `setDocumentLanguage` (`ops::lang`) |
| Bullets and numbering (`bulletsText`) | `listSettings` (`ops::list_settings`, dialog) |
| Select › (selectText, nav) | `selectAll` (`ops::clipboard`) — the container's first option, "Select all" |

### e. No command on the bus — the engine has no op (left at L1, never a no-op row)

* **Image / object model:** Save as picture (`textSaveAsPicture`), Actual size
  (`originalSizeText`), Convert to shape (`textConvertToShape`), Replace image (`textReplace`),
  Rotate (`textRotate`), Crop (`textCrop` + `textCropFill`/`textCropFit`/`textResetCrop`),
  Edit object (`textEditObject`), Resize to cell (`textStretchControl`), Follow move
  (`textFollow`), Horizontal line settings (`textHorizontalLineSettings`), Frame advanced
  settings (`advancedFrameText`).
* **Objects:** Distribute horizontally / vertically (`txtDistribHor`/`txtDistribVert`) — no
  distribute op (React-era `distributeObjectsHorizontally/Vertically`).
* **Styles:** Create new style (`saveStyleText`), Update %1 style (`updateStyleText`) — no
  style model op (the same gap as `formattingAsStyle`).
* **Links:** Edit link (`editHyperlinkText`), Copy hyperlink address (`copyHyperlinkText`),
  Remove link (`removeHyperlinkText`) — `ops::links` owns `link` only.
* **Content controls:** Remove content control (`textRemoveControl`), Content control
  settings (`textEditControls`) — the bus has `insertContentControl` only.
* **Table menu:** Merge cells (`mergeCellsText`), Split cell… (`splitCellsText`), Table
  advanced settings (`advancedTableText`), Distribute rows / columns
  (`textDistributeRows`/`textDistributeCols`), Insert › Column left / Column right / Row
  above / Row below / Several rows/columns (`insertColumnLeftText`…`textSeveral`), Delete ›
  Cells (`textCells`), Row / Column / Cell (`rowText`/`columnText`/`cellText`) — the bus has
  `insertTable` only; the leptos menu has no table context.
* **Lists:** Start new list (`textStartNewList`), Set numbering value
  (`textStartNumberingFrom`), Continue numbering (`textContinueNumbering`), Adjust list
  indents (`textIndents`) — no numbering-value op on the ribbon.
* **Fields:** Update field (`textRefreshField`), Edit field (`textEditField`), Toggle field
  codes (`textFieldCodes`), Clear field (`textClearField`) — `ops::fields` inserts fields, it
  does not edit/toggle them.
* **Equation:** Equation settings (`advancedEquationText`) — the bus has `equation` (insert
  panel), no settings dialog.
* **Spell-check menu:** Ignore (`ignoreSpellText`), Ignore all (`ignoreAllSpellText`), Add to
  dictionary (`toDictionaryText`) — `ops::spell` owns `toggleSpellCheck` only (no per-word
  ignore op, no dictionaries embedded).

### f. Registered divergences (LOUD in the ledger — not menu rows until the model exists)

Edit wrap boundary (`textEditWrapBoundary` — Phase 5/WO-22: no vector contour model),
Edit points (`textEditPoints` — no point model).

### g. Browser-native / another ribbon surface

Print selection (`txtPrintSelection` — the browser's print sheet; the shipped row keeps its
honest `UNAVAILABLE` answer), Spellcheck (`spellcheckText` — the Review tab / F7
`toggleSpellCheck` toggle, not a menu row), Loading variants… (`loadSpellText` — a loading
placeholder), More variants… (`moreText` — a container).

### h. Containers and uncatalogued spares (never a row to wire; verdict n/a)

Align (`textAlign`), Arrange (`textArrange`), Wrapping style (`textWrap`), Advanced settings
(`advancedText`), Insert (`insertText`), Delete (`deleteText`), Table (`tableText`), Select
(`selectText`), Text alignment (`AlignText`), the spare captions `", "` (`", "literal`),
Remove (`textRemove`), Settings (`textSettings`), Content control (`textContentControls`).

## 4. Measured backlog of the surface itself (not of these rows)

* **The opener collapses the selection.** The canvas `mousedown` handler places the caret on
  ANY button, so a real right-click empties a text selection before the menu opens — every
  selection-dependent row (cut/copy/paste/addComment/link/formattingAsStyle) acts on nothing
  (X-CTX-PROBE finding). The align rows are immune by nature (a collapsed caret is their
  target) and the z-order rows because the select tool's mousedown IS the hit-test that
  selects the shape. Fix belongs to the opener (snapshot/restore the selection around the
  right-click), not to the rows.
* **Clipboard API on insecure http.** `navigator.clipboard` is undefined on the plain-http
  origin (secure-contexts-only): copy/cut/paste throw before any status. Not a menu bug.
* **Ctrl+Z after a ctx-menu engine mutation is destructive** (pops nothing, eats one trailing
  character — the S-PROBE empty-undo bug re-measured by X-CTX-PROBE). The probe therefore
  restores by reload and verifies byte-identity with the boot model; it never presses undo.

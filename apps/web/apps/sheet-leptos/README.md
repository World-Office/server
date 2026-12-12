# wo-sheet-leptos — the World-Office SPREADSHEET (xlsx) editor in Rust → wasm

A thin binary on [`wo-editor-shell`](../../../../core/crates/wo-editor-shell) over the repo's
[`wo-sheet`](../../../../core/crates/wo-sheet) cell engine, with
[`wo-ooxml`](../../../../core/crates/wo-ooxml) as the xlsx packaging. The layout is copied 1:1
from the **visio-leptos reference port**: one wasm module (Leptos 0.8 + trunk): command bar,
status line, grid canvas, sheet tab strip, command meanings and document model. No JS glue,
no React.

Behavior source: the React app at
`/home/weiss/git/wo-server-fleet/apps/web/apps/spreadsheeteditor-react` (`App.tsx`,
`lib/univer-command.ts` — the command vocabulary, `lib/conversion.ts`, the sheet
`SheetTabBar`, `FormulaBar`, Toolbar) — read-only reference, ported where the engine can
honestly back it.

```sh
trunk build --release                  # → dist/ (serve dist/ on any static server)
cargo test                             # 30 host tests — xlsx adapter, raster, command bus, fixture
WO_E2E_NODE_MODULES=/tmp/wo-pw/node_modules bash gate/smoke.sh   # build + serve + Playwright probe
WO_WRITE_FIXTURE=1 cargo test write_fixture                      # regenerate tests/fixture/sample.xlsx
```

## Rendering path: the wo-sheet rasterizer, NOT Univer — and why (the honest record)

The task asked to try Univer (`@univerjs/presets` as a JS dependency loaded via
wasm-bindgen dynamic import — the React app's approach) first, with the shell
CanvasPageView + a read-only sheet rasterizer as the sanctioned fallback, and to record
which path shipped. **The rasterizer path shipped.** Univer was probed and does not fit
this app's architecture:

* the Leptos/trunk app is ONE wasm module with **no JS bundler and no node_modules** —
  Univer ships as bundled ESM/UMD JS that has to be served next to the wasm and
  `import()`-ed at runtime (megabytes of third-party JS vendored into a Rust-first repo),
  which breaks the app's "no JS glue" invariant that the word and visio ports share;
* Univer needs **a DOM surface it owns** (it mounts its own canvas/DOM tree and event
  system); the shell's `CanvasPageView` contract hands the app RGBA bytes, not a DOM root;
* the acceptance gate builds offline (`trunk build` + a static server + Playwright) —
  a CDN `import()` would make the gate flake on the network.

What the app does instead: `wo-sheet` is the editing brain (real `SheetOp`s — the same
ops the engine ships), `wo-ooxml` reads/writes the xlsx zip, and `src/raster.rs` paints
the grid (header bands, gridlines, styled cell values in the 3×5 pixel font, selection
boxes) through the shell's `PagePixels` seam. Editing is real (styles, merges, sort,
insert/delete rows+cols, formulas, copy/cut/paste, find/replace, sheet management); only
what the raster cannot draw is an honest gap. Editing is NOT read-only — the "read-only
render" fallback caveat only applies to what the grid cannot show (fonts, sparklines,
charts), and those commands refuse instead of faking.

## What is proven where

| Claim | Proven by |
|---|---|
| `?doc=<url>` boots a real XLSX through the shell's fixed boot order, reports `ready — 2 sheet(s), 25 cell(s)` | `gate/smoke.cjs` (boots `tests/fixture/sample.xlsx`) |
| The grid really painted (header bands + gridlines are ink) | smoke.cjs pixel census (≈68k non-white px) |
| Sheet tabs render both sheets with the active one marked; tab click switches | `SheetTabs` + `ops::tests::sheet_verbs_*`, smoke.cjs |
| Bold on the selected cell → real model change → honest status (`bold ok — bold on A1 — …`) | smoke.cjs click, `ops::tests::toggles_flip_*` |
| A style command on an EMPTY cell still creates the cell (never a silent no-op) | `ops::tests::toggles_flip_*` (the fixture sheet's A1 pre-exists; the blank-sheet tests cover creation) |
| Styles survive open → save (xlsx round trip), incl. bold/fill/numfmt/alignment | `xlsx::tests::workbook_survives_an_xlsx_round_trip_cell_for_cell` |
| Sort really reorders the used block; insert/delete rows+cols shift the grid | `ops::tests::sort_reorders_*`, `insert_and_delete_rows_and_columns_shift_the_grid` |
| Formulas are real engine cells (`=SUM(A1:B3)` stored raw + cached value) | `ops::tests::formula_verbs_*` |
| Copy/cut/paste walk real cell blocks (session clipboard + `SheetOp::Paste`) | `ops::tests::copy_cut_paste_round_trip_*` |
| Find/replace search and edit the active sheet and report match counts | `ops::tests::find_and_replace_*` |
| Sheet add/remove/rename/duplicate/select on the tab strip | `ops::tests::sheet_verbs_*` |
| Print/page-setup host: `cmd-page-size` / `cmd-orientation` / `cmd-margins` apply a per-sheet `SheetPrint` (ECMA paper code, orientation, inch margins) that the xlsx serializer honours as `<pageSetup>` + `<pageMargins>` — `setPageSize ok — A4 landscape` | `ops::tests::page_setup_*` (bare-click defaults, value args, xlsx round trip + undo), `wo-sheet::tests::test_set_page_setup_*`, `test_sheet_print_model_helpers` |
| Undo/redo walk the REAL serialized states; a refused mutation leaves the doc untouched | `ops::tests::undo_*`, `a_refused_mutation_*` |
| Zoom (combo + in/out) drives sheet px sizes and repaint | `ops::tests::zoom_*`, smoke.cjs |
| The bar and the bus own EXACTLY the same commands (no void, no dead ownership) | `ops::tests::bus_and_bar_agree_exactly_*` (`CommandBus::audit` clean) |
| Stub commands answer honestly, never fake ok (ADR-F4) | `ops::tests::formula_verbs_*` (stub loop), smoke.cjs filter refusal |
| The raster adapter: header bands, gridlines (toggleable), styled fills/text, frozen-pane lines, selection boxes, thumbnails at any scale | `raster::tests` (5 tests) |
| The committed fixture is a real engine round-trip (serialize → commit → open → paint) | `ops::tests::the_committed_fixture_*`, `write_fixture` |
| Zero page errors under a full smoke interaction | smoke.cjs final assert |

## Layout

| file | role |
|---|---|
| `src/lib.rs` | boot (`?doc=` / `?doc_id=` / blank via the shell's `boot_document`), the frame view (shell `CommandBar` + `CanvasPageView` + `SheetTabs` + `StatusBar`), click-to-select, the async file verbs (docclient save, conversion export → Blob download; ODS export is LOCAL via wo-sheet) |
| `src/ops.rs` | `AppCtx` (all state as signals + the ONE `mutate` path with undo snapshots), the seven `OpModule`s (format / data / sheets / view / file / edit / stubs), `bar_tabs()` — the bar spec |
| `src/raster.rs` | the LOCAL sheet→RGBA adapter (wo-sheet ships model+ops only): header bands, gridlines, 3×5 pixel font (bold double-strike), selection boxes — never in the shell |
| `src/xlsx.rs` | the LOCAL xlsx↔engine adapter: `parse_xlsx_book` → `wo_sheet::Workbook`, `Workbook` → `serialize_xlsx_book`, PLUS the app's own `xl/styles.xml` reader (the engine's xlsx parse drops the style table) and A1-ref helpers |
| `tests/fixture/sample.xlsx` | the smoke fixture — 2 sheets (Budget/Notes), styled header, formulas, a merge, 4.3 KB (regenerable via `WO_WRITE_FIXTURE=1`) |
| `gate/smoke.sh` + `gate/smoke.cjs` | build + private-port serve + Playwright probe (the visio/ribbon idiom) |
| `trunk.toml` | trunk config (lowercase on purpose — the gate checks this exact path; trunk 0.22 reads it) |

## The command set (82 — the React router vocabulary, ported where the engine backs it)

**File** (4) — `newDocument` `saveDocument` (docclient) · `exportOds` (LOCAL wo-sheet
ODS writer) · `exportPdf` (shell conversion client → Blob download).

**Home** (21) — `bold` `italic` `underline` `strikethrough` `increaseFontSize`
`decreaseFontSize` `fontFamily` `textColor` `fillColor` `alignLeft` `alignCenter`
`alignRight` `mergeCells` `unmergeCells` `numberFormatCurrency` `numberFormatPercent`
`increaseDecimal` `decreaseDecimal` (all REAL: `SheetOp::SetStyle`, per-field merge,
empty cells created on demand) · `clearFormatting` (real direct edit) ·
`conditionalFormat` (REAL: the engine's `AboveAverage` rule over the selection) ·
`removeConditionalFormat` (REAL: the exact inverse of the set op — it strips the rule's
accent fill from every selected cell that still carries it, a direct model edit because
`wo-sheet` bakes conditional styles into cells and ships no removal op; it refuses
honestly when nothing in the selection carries the fill).

**Data** (19) — `sort` `sortAscending` `sortDescending` `insertRow` `insertColumn`
`deleteRow` `deleteColumn` (REAL engine ops) · `sum` `funcAverage` `funcCount` `funcMin`
`funcMax` (REAL: the formula is stored as an engine cell raw, e.g. `=SUM(A1:B3)`, with
the honest note that display shows formula text — wo-sheet has no recalc pass here) ·
`funcIf` `funcVLookup` (REAL via the FUNCTION-ARGUMENTS HOST — see below) ·
`filter` `insertCells` `deleteCells` `pivotTable` `dataValidation`
(ALL REAL: filter installs the engine autofilter, insert/delete cells shift the grid,
pivot writes the summarized grid, and dataValidation authors a rule into
`Sheet.validations` — `SheetOp::SetValidation` — enforced by the engine's validator:
`whole,min,max` / `decimal,min,max` / `textlen,n` / `list,v1,v2,…` / `clear`, plain
click = whole-number 0..100 over the selection or used block; existing values that
violate the rule are flagged on the status line).

**The function-arguments host** (`funcIf` / `funcVLookup`, the React insert-function
wizard's pattern): the click opens a small panel under the bar (`FuncPanel` in lib.rs)
with one input per argument, pre-filled with sensible defaults (target = the active
cell, table = the used block). Confirm builds the formula (`ops::build_if_formula` /
`build_vlookup_formula` — argument validation happens at the host, never stored
half-written), EVALUATES it — IF through `wo_formula::eval`'s function table, VLOOKUP
through the app's own `eval_vlookup` (`wo-formula`'s evaluator has no lookup functions;
the `functions/` module of that crate is dead code not included by its lib.rs) — then
stores the formula in the target cell with the evaluated value on the status line. A
formula the engine cannot evaluate (e.g. `#N/A`) is still stored, with the engine's
error on the status — a spreadsheet stores what you typed. Escape / a grid click /
Cancel close the host without storing.

**Sheets** (5) — `insertSheet` `deleteSheet` `renameSheet` `duplicateSheet`
`selectSheet` (REAL; the tab strip drives the same `select_sheet` path; rename takes
`value=NewName` or — plain click — renames the active sheet to the next free
`Sheet<n>`; the rename goes through `SheetOp::RenameSheet`, which rewrites every
cross-sheet formula ref so other sheets' refs stay intact).

**View** (9) — `zoom` `zoomIn` `zoomOut` `toggleGridlines` `colWidth` `rowHeight`
(REAL) · `setMargins` `setOrientation` `setPageSize` (honest refusals — no print host).

**Edit** (24: 11 real + 13 honest refusals) — `undo` `redo` `cut` `copy` `paste` `find` `replace` (ALL REAL —
copy/paste through a session clipboard + `SheetOp::Paste`; find searches raw AND
evaluated formula results and answers ok with the true match count (`value=term`, or
the selection's value on a plain click); replace takes `value=old=new`, or — plain
click — freezes the active formula cell into its computed value) ·
`wrapText` and the 3 `insert*Sparkline` are REAL too (see below) · the 6
`insert*Chart`, `bringForward`
`sendBackward` `bringToFront` `sendToBack` `alignObjects` `groupObjects`
`ungroupObjects` (honest refusals: charts are a wo-chart
host, arrange verbs target floating objects a grid has none).

**Wrap text** (`wrapText`): a REAL render toggle. `CellStyle` has no wrap field (the
engine model is out of this app's reach), so the wrapped cells live in
`AppCtx::wrapped` — app render state keyed `(sheet, row, col)` — and the raster
re-flows the wrapped values onto the lines that fit the cell width
(`raster::wrap_text`, greedy, hard-splitting words that cannot fit). Lines past the
cell height clip, exactly like a grid without row auto-fit. The caveat: the flag is
render state, so it does not survive undo of other ops or an xlsx round-trip.

**Sparklines** (`insertLineSparkline` / `insertColumnSparkline` /
`insertWinLossSparkline`): a minimal real model. `wo-sheet` ships no sparkline model,
so `AppCtx::sparks` carries them (`Spark { kind, sheet, at, src }`, one per cell —
inserting over a cell replaces it). Source = the selection, or the used data block for
a single-cell selection (the sort command's rule); no numeric values in the source is
an honest refusal. The raster draws the chart INSIDE the target cell: a Bresenham
polyline for line, scaled thin bars for column, green/red zero-tick bars for win/loss.
Same caveat as wrap: the model is app-local, so sparklines are not serialized into xlsx.

**Charts** (`insertColumnChart` / `insertLineChart` / `insertPieChart` /
`insertBarChart` / `insertAreaChart` / `insertScatterChart`): real wo-chart models,
session-held. `src/lib.rs` compiles `core/crates/wo-chart/src/model.rs` VERBATIM via
`#[path]` — a crate path dependency is impossible from a standalone trunk workspace
(the manifest inherits from the server root's `[workspace.package]` and the walk-up
stops at the nested `core/Cargo.toml`), so the bridge compiles the model file itself:
the ChartKind/Series the commands build are the engine's own types, and wo-chart's own
model tests run under `cargo test` here. `AppCtx::charts` carries them
(`SheetChart { sheet, anchor, source, chart: Chart }`, one per anchor — inserting over
an anchor replaces it), same shape as the sparklines. Source = the selection, or the
used data block for a single-cell selection (the sparkline/sort rule); the series are
read off the sheet per column (a text header cell names its column's series, numeric
cells are its points) and no numeric values is an honest refusal. The probe arm
`woProbe('charts')` reads each chart's ChartKind back through wo-chart's serde
("column", "line", "pie", "bar", "scatter", "area"). The caveat, DECLARED and
test-pinned: the model is app-local, the xlsx writer ships no drawing part
(`xl/drawings/` + `xl/charts/` — `src/xlsx.rs`), so charts do NOT survive a
save/reload yet; they DO survive undo (undo snapshots are workbook bytes and the
session list is render state). The xlsx drawing-part leg is the engine-side follow-up.

The React router's aliases fold onto the same handlers (`currencyFormat` →
`numberFormatCurrency`, `percentFormat` → `numberFormatPercent`, `decimalFormat` →
`decreaseDecimal`, `conditionalFormatting` → `conditionalFormat`); owning only the
canonical names keeps the bar/bus audit exact.

## Honest gaps (never fake ok)

- Number formats are stored and round-trip, but the RASTER shows raw values (no
  `0.00%` re-rendering — `wo-sheet`'s `format` module is not wired into the paint).
- Formula cells display their formula text, not a recalculated result (the
  function-arguments host is the one exception: it reports the evaluated value at
  confirm time).
- Charts: REAL session-held wo-chart models (see the Charts section above) whose xlsx
  save leg (an `xl/drawings/` + `xl/charts/` drawing part) is DEFERRED — the loss on
  save/reload is asserted by a test, never hidden. Pivot authoring beyond the app's
  one config, print page-setup: honest refusals (see the command set above).
  Data-validation rules live in the engine
  model (`Sheet.validations`) but do NOT survive an xlsx round-trip yet (the
  wo-ooxml writer has no `<dataValidation>` element) — the undo snapshots share
  that limitation, like charts were before they moved to the session model (session
  charts DO survive undo — see the Charts section).
- Wrap text + sparklines live in app render state (`AppCtx::wrapped` / `AppCtx::sparks`)
  because `CellStyle` has no wrap field and there is no sparkline model in the engine —
  the commands are REAL in the app (the raster renders both, with tests), but neither
  survives an xlsx round-trip; wiring them into the engine model is the engine-side
  follow-up (an engine task, outside this app's scope).
- Column widths convert xlsx character-widths ↔ engine points at 1 char ≈ 7 pt.
- Styles beyond `CellStyle`'s fields (borders, theme colors, rich values) are not
  preserved across open→save.
- `newDocument` uses a blank local workbook unless the docserver's new document is
  actually an XLSX — the status line always says which happened (the docserver's default
  is a docx; `wo-renderer-wasm::create_document` is docx-only and is NOT used here).

## Leptos 0.8 notes carried over from the shell/visio port

`RwSignal` + `with_untracked`/`update_untracked` for the doc, one `Effect` per canvas
tracking only `pages.rev`, `Arc<dyn Fn>` for `PagePixels` (Send bound — hence `Mutex`
undo/clipboard stacks, not `RefCell`), components take owned data (the tab strip clones
its `Arc<AppCtx>` per closure — a non-`Copy` capture in two closures of one view needs
two clones), and `#[prop(optional)] Option<T>` strips the Option at the call site.

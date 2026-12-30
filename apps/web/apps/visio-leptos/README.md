# wo-visio-leptos — the World-Office DIAGRAM (Visio) editor in Rust → wasm

The **reference port** for the format apps on the generic editor substrate: a THIN binary on
[`wo-editor-shell`](../../../../core/crates/wo-editor-shell) over the repo's
[`wo-visio`](../../../../core/crates/wo-visio) VSDX engine. The pdf / slide / sheet apps copy
this layout 1:1. One wasm module (Leptos 0.8 + trunk): command bar, status line, canvas,
command meanings and document model. No JS glue, no React.

Behavior source: the React app at
`/home/weiss/git/wo-server-fleet/apps/web/apps/visioeditor-react` (`FlowchartCanvas.tsx`,
`wasm-renderer.ts` — 960×640 DPR canvas, `totalPages`, DocumentHolder, Toolbar command set,
MiniMap, ContextMenu) — read-only reference, ported where the engine can honestly back it.

```sh
trunk build --release                  # → dist/ (serve dist/ on any static server)
cargo test                             # 32 host tests — raster adapter, command bus, fixture
WO_E2E_NODE_MODULES=/tmp/wo-pw/node_modules bash gate/smoke.sh   # build + serve + Playwright probe
WO_WRITE_FIXTURE=1 cargo test write_fixture                      # regenerate tests/fixture/sample.vsdx
```

## What is proven where

| Claim | Proven by |
|---|---|
| `?doc=<url>` boots a real VSDX through the shell's fixed boot order (`?doc=` > `?doc_id=` > blank), reports `ready — 1 page(s), 4 shape(s)` | `gate/smoke.cjs` (boots `tests/fixture/sample.vsdx`) |
| The canvas really painted (palette-colored shapes are ink, not a white page) | smoke.cjs pixel census (≈95k non-white px) |
| Insert → real model change → honest status (`insertRectangle ok — shape Rectangle.1 (#5) …`) | smoke.cjs click, `ops::tests` |
| The text-replace host: value-less it re-labels the selection (or the whole document) from the model names; `find=…&with=…` swaps label text and counts occurrences; all undoable | `ops::tests::replace_*` |
| The interface theme flips a real `dark` state and answers ok (`toggleThemeVisio ok — dark theme on …`) | `ops::tests::toggles_flip_honestly…`, sweep |
| Click-to-select hit-test + selection overlay markers | `AppCtx::hit_test` host tests, canvas click wiring |
| Connect needs exactly 2 selected shapes, refuses honestly otherwise (and refuses cross-page pairs) | `ops::tests::connect_*` |
| Move/nudge honors the 0.25 in snap grid; delete removes glued connectors too | `ops::tests` |
| Undo/redo walk the REAL serialized states; a refused mutation leaves the doc untouched | `ops::tests::undo_*`, `a_refused_mutation_*` |
| Zoom (combo + in/out + fit-to-page/width) drives page px sizes and repaint | `ops::tests::zoom_*`, `fit_*`, smoke.cjs |
| The bar and the bus own EXACTLY the same 30 commands (no void, no dead ownership) | `ops::tests::bus_and_bar_agree_exactly` (`CommandBus::audit` clean) |
| Unimplemented commands answer honestly, never fake ok (ADR-F4) | `ops::tests::toggles_flip_honestly_and_stubs_refuse_without_faking` |
| The raster adapter: fill/stroke per silhouette (rect/rounded/diamond/ellipse), connectors with arrowheads, 3×5 label font, honest errors | `raster::tests` (9 tests) |
| The committed fixture is a real engine round-trip (serialize → commit → parse → paint) | `ops::tests::the_committed_fixture_parses_and_paints` |
| Zero page errors under a full smoke interaction | smoke.cjs final assert |

## Layout

| file | role |
|---|---|
| `src/lib.rs` | boot (`?doc=` / `?doc_id=` / blank via the shell's `boot_document`), the frame view (shell `CommandBar` + `CanvasPageView` + `StatusBar`), click-to-select, the async file verbs (docclient save / conversion export → Blob download), the minimap |
| `src/ops.rs` | `AppCtx` (all state as signals + the ONE `mutate` path with undo snapshots), the six `OpModule`s (shapes / connect / select / view / file / edit), `bar_tabs()` — the 30-command bar spec |
| `src/raster.rs` | the LOCAL visio→RGBA adapter (wo-visio ships parse+serialize only): silhouettes, connectors, 3×5 pixel font — never in the shell |
| `tests/fixture/sample.vsdx` | the smoke fixture, serialized with the real engine (regenerable via `WO_WRITE_FIXTURE=1`) |
| `gate/smoke.sh` + `gate/smoke.cjs` | build + private-port serve + Playwright probe (the ribbon-leptos common.sh idiom) |
| `trunk.toml` | trunk config (lowercase on purpose — the gate checks this exact path; trunk 0.22 reads it) |

## The command set (30)

**File** — `newDocument` `saveDocument` (docclient) · `exportSvg` `exportPng`
(shell conversion client → Blob download).
**Home** — `insertRectangle` `insertProcess` `insertDecision` `insertEllipse`
`duplicateShape` `moveShape` `deleteShape` `connectShapes` `selectAll` `clearSelection`
`undo` `redo`.
**View** — `zoom` (combo, the React ribbon's zoom-level options) `zoomIn` `zoomOut`
`fitToPageVisio` `fitToWidthVisio` `toggleMinimap` `toggleSnapToGrid` `toggleThemeVisio`
(a real dark theme: a `dark-canvas` class on the body inverts the canvases, word's
dark-document idiom) `toggleEditorMode` (canvas ⇄ the generated outline textarea —
PZ-EDITOR-MODE).
**Edit** — `replace` (the text-replace host: value-less it re-labels the current selection
— or every shape, when nothing is selected — from the model's own names; `find=…&with=…`
swaps text and counts occurrences) · `cut` `copy` `paste` `find` `formatDocument` — honest
refusals (they were Monaco code-editor commands in the React app; no clipboard/find host is
wired here yet).

## Honest gaps (never fake ok)

- **cut / copy / paste / find / formatDocument** refuse with a reason — no clipboard host,
  no find host yet.
- `toggleEditorMode` is a REAL surface flip now (PZ-EDITOR-MODE): canvas view ⇄ a
  generated OUTLINE view — a read-only mono textarea re-rendered from the LIVE document
  on every flip (one line per node: id/name + silhouette kind; one per edge: `from -> to`;
  header carries the title and node/edge counts). The honest v1 of the React app's editor
  mode (which revealed a Monaco code editor over the flowchart): NO Monaco — a code-editor
  dependency would blow the bundle floor, so the surface is generated text. History: the
  pre-X10 bar deliberately dropped the button ("a control for a nonexistent mode");
  the X10-RIBBON pinned-spec bar renders the spec row again, and since PZ-EDITOR-MODE the
  command has a real surface to flip.
- `toggleWordWrap` flips the store flag only: the React app's `wordWrap` is a dead
  store-only toggle (never read; Monaco not mounted in this port).
- **Cross-page connectors**, custom-geometry arcs/NURBS/Béziers (only MoveTo/LineTo/Rectangle
  segments rasterize), sub-shapes, rotation and DPR scaling are not implemented; the README
  of the engine's model covers what `wo-visio` parses but this adapter does not draw.
- **newDocument** uses a blank local diagram unless the docserver's default new document is
  actually a VSDX — the status line always says which happened (the docserver's default is
  a docx; `wo-renderer-wasm::create_document` is docx-only and is NOT used by this app).
- Multi-page: all pages render (the word app's page column); page TABS in the status bar are
  not ported — inserts land on page 1.

## Leptos 0.8 notes carried over from the shell/word app

`RwSignal` + `with_untracked` for the doc reads (never `get()` on a whole document); the
doc signal is WRITTEN tracked (`update`) since PZ-EDITOR-MODE so the outline view's Memo
follows live edits in place, while the canvases stay on the cheap path — one `Effect` per
canvas tracking only `pages.rev`; `Arc<dyn Fn>` for `PagePixels`
(Send bound — hence `Mutex` undo stacks, not `RefCell`), components take owned data.

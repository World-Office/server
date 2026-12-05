# wo-presentation-leptos — the World-Office presentation editor in Rust → wasm

The PowerPoint (pptx) editor as ONE wasm module (Leptos 0.8 + trunk, no JS glue): a thin
app on the generic **`wo-editor-shell`** over the repo's pptx engine, following the
**`visio-leptos` reference port** 1:1 (structure, boot order, command bus, raster adapter,
smoke gate).

```
┌──────────────────────────── this crate ────────────────────────────┐
│ src/lib.rs    wasm wiring: boot (?doc=/?doc_id=), file verbs,      │
│               click-to-select, slide list, slide-text editor       │
│ src/ops.rs    the command meanings: AppCtx + 6 OpModules owning    │
│               the React toolbar's 33 commands + the bar spec       │
│ src/raster.rs the slide-local RGBA adapter (slides → pixels)       │
└──────────┬─────────────────────────────────┬──────────────────────┘
           │                                 │
   core/crates/wo-editor-shell      core/crates/wo-ooxml
   (canvas, command bus, docclient, (PPTX parse + serialize —
    conversion client, app frame)    the model the docserver's own
                                     pptx converter runs on)
```

## Where which piece lives (and why)

* **Shell does the generic work** — command bar, status line, `?doc=`/`?doc_id=` boot, the
  `/api/documents` client, the conversion client (`/api/conversion/convert`), the page
  canvas. Slides ARE shell pages: page navigation = slide navigation.
* **The engine is `wo-ooxml`** — the byte format rides the model the docserver's pptx
  converter itself uses (`OoxmlParser::parse_pptx` over the zip, `serialize_pptx` back).
  Save is engine-serialize → docclient; export runs through the shell's conversion client
  (pptx → html) or downloads the serialized pptx directly.
* **`wo-slide` is NOT the byte engine here** (the honest record): `wo-slide` is a parallel
  engine whose `Presentation`/`SlideOp` model has no pptx byte IO and no slide rasterizer
  (its only render surface is `render_embedded_chart` for chart parts). So the raster is a
  **slide-local adapter** (`src/raster.rs`) over the loaded model, and slide-level ops
  (add/duplicate/delete/move up) are implemented on the app model — real code, not honest
  shrugs. Revisit if wo-slide grows pptx IO.
* **The engine namespace gap the app compensates for**: the serializer writes shape fills
  into `<p:spPr>`, but `parse_pptx_fill` greps `a:spPr`, so a parsed deck comes back with
  every shape fill dropped. The app re-attaches them (`ops::reattach_fills` — per slide
  part, per shape id, the first `<a:solidFill><a:srgbClr>`) instead of painting white
  decks. Engine-side namespace fix is the follow-up (core/crates/wo-ooxml is out of this
  app's scope); when it lands, re-attach becomes a no-op and can be deleted.

## Commands — the React toolbar's 33

`apps/web/apps/presentationeditor-react` (fleet clone, read-only) is the behavior spec:
`presentation-commands.ts` + the Toolbar's inline navigation five + the insert palette.
The bar (`ops::bar_tabs`) ships exactly those 33 names across five tabs, and the bus's
six modules own exactly them (`CommandBus::audit` is the free wiring test):

| Tab | Commands |
|-----|----------|
| File (4) | newDocument, saveDocument, exportHtml, exportPptx |
| Home (14) | addSlide, duplicateSlide, deleteSlide, moveSlideUp, goToFirst/Prev/Next/LastSlide, moveShape, deleteShape, selectAll, clearSelection, undo, redo |
| Insert (4) | insertTextBox, insertShape, insertConnectorStraight, insertChart |
| Design (6) | setBackgroundSolid/Gradient/None, setSlideSizeStandard/Widescreen, setTransitionFade |
| View (5) | zoom, zoomIn, zoomOut, fitToSlide, toggleSlideList |

Every command answers a human sentence on the status line — `ok — <effect>` or
`— <honest reason>`; nothing fakes success. The file verbs are async docserver round-trips
dispatched before the sync bus (the bus still owns the names, so the audit stays clean).

## The edit surfaces

* **Canvas** — the shell's `CanvasPageView` paints every slide as a page; clicking a slide
  selects it (current slide) and hit-tests shapes topmost-first (selection overlay).
* **Slide list** — the React LeftMenu/SlideThumbnails parity: one thumbnail canvas per
  slide painted through the SAME raster seam at thumbnail size; click = go to that slide;
  the highlighted row tracks the current slide.
* **Slide text editor** — the React SlideTextEditor parity: select one text-bearing shape
  and a panel binds to its text; Apply rewrites the shape's first run through the same
  mutate path the bus commands use (undo snapshots included). The 3×5 pixel font is the
  raster's honest face (same tradeoff the React canvas and the visio port made).

## Running

```sh
cargo test                      # host tests (engine roundtrip, bus/bar audit, fixtures)
trunk build --release           # dist/ bundle
bash gate/smoke.sh              # boots tests/fixture/sample.pptx via ?doc= in Playwright
```

Regenerate the committed fixture (3 slides / 8 shapes, serialized by the real engine):

```sh
WO_WRITE_FIXTURE=1 cargo test write_fixture
```

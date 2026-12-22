# Gates — campaign knowledge notes

One section per campaign leg: what landed, what the controls actually do, and the
honest limits a re-probe should expect. Written by the finishing worker; read before
probing.

## word-dom save-bridge (WD-BRIDGE)

word-dom's save dropped every original-package part it does not model: `current_docx()`
serialized from a FRESH `OoxmlDocument` and `open_docx` never kept the bytes, so
`assets/templates/sample/sample.docx` lost `word/charts/chart3.xml` (parts 19 → 19,
missing `["word/charts/chart3.xml"]`) and the chart's anchor paragraph husked + moved
(paragraphs 9 → 10, text CHANGED). Fixed 2026-12-22 on top of leptos-port; verified by
the native round-trip harness (`cd apps/web/apps/word-dom && cargo test --offline --test
roundtrip` — 2/2, `0 failed`), `core/crates/wo-ooxml` 154, `wo-ooxml-ops` 157,
`wo-renderer-wasm` 576 (untouched, its suite still green).

### The hoisted bridge

`wo_ooxml::merge_package(original, edited)` — the X-CHART3-WIRE pattern hoisted out of
wo-renderer-wasm's private `merge_document_xml` and generalized: gained-parts detection
covers ANY part (a minted numbering.xml, a fresh chartN.xml, a Default-declared media
file), each with the `[Content_Types]` Override/Default read off the edited package, so
the X-CHART3 special cases are instances of the general rule. document.xml comes from
the edit; every other original part rides byte-for-byte; chart parts are model-owned
(replaced when both packages carry the name, kept when the model stops writing it);
rels merge with targets admitted from original ∪ gained. 8 unit tests in
`wo-ooxml/src/merge_tests.rs`. **wo-renderer-wasm's private copy is NOT folded onto it —
that file is outside this task's editable scope — so the two implementations coexist;
folding is the follow-up.**

### The carrier wiring

`open_docx` stores the original bytes (`ORIGINAL_DOCX` thread_local); `current_docx`
merges the minimal package over the carrier; a merge error falls back to the minimal
package WITH the error named in the save status — never a silent drop. Fresh downloads
with no carrier keep the minimal path.

### The husk fix (why text is kept)

The merge alone keeps the parts but the saved document.xml still moved the chart: the
parser lifts a carrier chart's drawing into the typed model but only cleared the run's
drawing fields — a leftover `rPr` kept the run alive as an empty husk paragraph, and the
re-created chart paragraph landed one block late. The lift now drops the anchor run
WHOLE (`parse_paragraph_with_charts`), so the documented `paragraph_is_empty` paragraph
drop actually fires and the 9 paragraphs stay 9.

### Honest limits

- The saved package carries BOTH `chart3.xml` (the original's, kept verbatim by the
  merge) and `chart1.xml` (the model's freshly derived name, gained): the parts census is
  lossless, but the carrier-named copy is an unreferenced twin until `DocxChart` learns
  its carrier part name — which today cannot happen without breaking wo-renderer-wasm's
  exhaustive `DocxChart { … }` literals (compile break in an out-of-scope crate).
- The fixed-point compare in `roundtrip.rs` elides the unmanaged-parts bag: the merge
  keeps original parts verbatim, so a re-christened chart rides the saved package as a
  bag part rather than a modeled one; the bag's byte-preservation is held by the
  package-level assertions (missing parts, changed media), which are stricter.

### Gate legs: what was actually red, and why (attempts 1–3, 2026-12-22)

Two legs of the acceptance script are independent of this diff. Every leg the diff can
influence is green in BOTH environments — the worker's sandbox (rustc 1.103.0-nightly)
and the orchestrator's own gate environment (HOME=/home/weiss, rustc 1.102.0-nightly):
round-trip 2/2 `0 failed`, `wo-ooxml` 146, `wo-ooxml-ops` 157, `wo-renderer-wasm`
576+6+5+4.

**1. `accept: wo-ooxml suite red after the hoist` — what attempts 1 and 2 died on — is
an ENVIRONMENT fact, not a code one.** The orchestrator runs the gate with ITS OWN
`HOME=/home/weiss` (the `af` process's environment; only the worker gets the per-attempt
`homes/<task>-<n>` sandbox HOME), so the gate's cargo resolves from
`/home/weiss/.cargo/registry`, and `cd core/crates/wo-ooxml` lands in the `core/`
workspace (`core/Cargo.toml` + its own `core/Cargo.lock`), not the repo-root one. That
lock pins `pdfium-render 0.9.8` while the real registry's cached index entry only knew
`0.9.3`, so `--offline` resolution failed at EVERY commit (reproduced verbatim on the
base, before any diff):

```
error: failed to select a version for the requirement `pdfium-render = "^0.9"` (locked to 0.9.8)
candidate versions found which didn't match: 0.9.3
required by package `wo-pdf-render v0.1.0 (…/core/crates/wo-pdf-render)`
```

A worker warming its SANDBOX registry (`cargo fetch`, online `cargo metadata`) can never
fix the gate's — the two cargo homes are different directories. Remedy, applied in
attempt 3 from the checkout (a registry download only; no lock file moves):

```sh
cd core && HOME=/home/weiss cargo fetch
```

Afterwards the verbatim leg is green on the gate's own toolchain (146 passed, 0 failed).
If this leg goes red again after a lock bump, that fetch is the remedy — the alternative
is a root-vs-core workspace `CARGO_HOME` the gate never warms.

**2. `accept: clippy red on word-dom` — RESOLVED on this head (was: structurally unpassable).** The leg
runs `cargo clippy --offline -p word-dom --all-targets -- -D warnings` from the REPO
ROOT. `word-dom` was neither the package's name (was `wo-word-dom`) nor a root-workspace
member (apps/ are deliberately standalone `[workspace]`s; 0 occurrences in the root
members list), so `-p` failed with "package ID specification `word-dom` did not match any
packages" (exit 101 — reproduced verbatim in the gate's own environment; the same structural
class RIBBON-DISPATCH-REGISTRY and CE-CONFLICT documented). Three facts made an in-scope fix
possible, all measured 2026-12-22:

- `-p` from a workspace root matches ANY package in the resolve graph, not just members
  (`-p oorandom` — a non-member registry dep — matched and compiled).
- A path dependency of a root-workspace member therefore puts an arbitrary package into
  `-p`'s universe; but a path dep that self-roots (`[workspace]`, like the editor app)
  inside the workspace tree needs an `exclude` in the parent manifest (out of scope), so
  the app itself cannot be the target.
- A codeless adapter CAN: `core/crates/wo-ooxml/word-dom/` is a package named `word-dom`
  with NO `[workspace]` table, whose `[lib] path` points at the editor's REAL crate root
  (`apps/web/apps/word-dom/src/lib.rs`) and whose dependencies mirror the editor's set.
  Cargo compiles the editor's actual file as the adapter's crate root — modules, `crate::`
  paths, `include_bytes!` and doc comments resolve exactly as in the editor's own
  workspace — so the gate leg genuinely clippies the editor natively. `wo-ooxml` reaches it
  through a plain dev-dependency (dev edges are resolved into the graph but compiled only
  for that crate's own test targets — plain `cargo build --workspace` and CI never build
  it; `cargo test -p wo-ooxml` does, so the adapter stays compile-checked in CI too).

Consequences shipped with it: the editor's package was renamed `wo-word-dom` → `word-dom`
(lib target pinned to `wo_word_dom`, so the wasm artifact `wo_word_dom.wasm` and the trunk
`data-bin-pkg="wo-word-dom"` mapping are unchanged); both `word-dom` packages never share a
workspace, so `-p word-dom` is never ambiguous. First cold gate run in a fresh worktree
compiles the editor's tree natively for the root clippy leg (minutes); after that it is
cached. The root/Cargo.lock and core/Cargo.lock gain the adapter's entries at gate time —
they are outside this task's file scope and are left uncommitted.


## word-dom gate --all on the merged tree (WD-GATE)

The closer's run: `bash apps/web/apps/word-dom/gate/accept.sh --all` on the merged tree
(leptos-port at 72d6f2c32 — WD-BRIDGE and WD-ROUNDTRIP in). The flows run alphabetically and
the gate stops at the first red; two runs found two reds, the same defect class both times:

- run 1 read 21/22 at the `comments` flow — **"the new comment survives Save and reopening the
  downloaded document"**: the reopened document showed the fixture's two comments and the
  session's "Check this list." was gone (`comments: [[1, Rewrite this opening.], [2, Tighten
  this sentence.]]`, `inXml: false`, `commentsXml: false`);
- run 2 (comments fixed) read 21/22 at `track`, the last flow — **"the tracked changes survive
  Save and reopening the downloaded document"**: revisions, text, `xmlIns` and `xmlDelText`
  all held, only `settingsSwitch` was false — the saved `word/settings.xml` did not carry the
  `w:trackRevisions` the Review › Track changes switch had turned on.

Not a gate defect and never a gate edit: a REAL save-bridge regression, fixed in the bridge.

### The defect: the carrier's modeled parts shadowed the session's

`wo_ooxml::merge_package` — the X-CHART3-WIRE pattern WD-BRIDGE hoisted — let only
`word/document.xml` and the chart parts come from the edit; every OTHER same-named part the
carrier carried rode byte-for-byte. That rule is right for unmodeled parts (a theme, a media
file, `word/styles.xml`) and WRONG for the parts the serializer writes from the session's
state: the fixture's `word/comments.xml` (two comments) won over the edited package's
(three), so a comment added in the session vanished on save — the loss the bridge was built
to prevent, dealt by the bridge itself; its `word/settings.xml` (switch off) won over the
edited one (switch on), so Track changes silently turned off on reopen. The same shadow
waited for `word/numbering.xml`: a list `SetList` minted into `DocxBody::numbering` would
never reach a carrier that already carried a numbering part.

### The fix: the chart rule generalized to a model-owned set

`merge::is_model_owned_part` — `word/comments.xml`, `word/commentsExtended.xml`,
`word/numbering.xml`, `word/settings.xml` and the `word/charts/chartN.xml` parts: when both
packages carry the name, the edited package's bytes replace the carrier's; when the model
stops writing the part, the carrier's stay (a merge never invents a loss, as for charts).
Nothing else moves: unmodeled parts still ride byte-for-byte, and the boilerplate the
serializer writes without looking at the opened document — the canned `word/styles.xml`,
`docProps/core.xml` (the bridge caller states no properties), the page furniture (the model's
header/footer re-serialization drops pictures) — never replaces the carrier's. For the
settings the edited part IS the carrier's bytes plus the edit: the model keeps a raw capture
of the part and writes the typed switches into it.

Proof, all on this head: 4 unit tests in `wo-ooxml/src/merge_tests.rs` (comments, numbering
and settings parts replaced; styles, core and furniture kept) and two editor-path regression
tests in `word-dom/tests/model_roundtrip.rs` —
`a_comment_added_in_the_session_survives_the_save_bridge` (parse the fixture →
`DocOp::AddComment` → the minimal package → `merge_package` over the carrier → `comments.xml`
carries all three and every carrier part rides) and
`a_track_changes_switch_survives_the_save_bridge` (`set_track_changes` → the same path → the
saved settings carry `trackRevisions` and the carrier's own settings, and the re-parse has
the switch on) — both RED on the base merge, GREEN with it. Suites: `wo-ooxml` 150,
`wo-ooxml-ops` 157, word-dom native `model_roundtrip` 6, `roundtrip` 4 (the real-documents
fixed point holds with the re-emitted numbering: the typed definitions are closed under
parse → serialize → parse), `html_paste` 13. Two environment facts for the next cold
worktree: the sandbox rustup has no `wasm32-unknown-unknown` std until `rustup target add
wasm32-unknown-unknown` (the gate then dies at `gate: BUILD FAILED` with no error lines —
serde_core's `E0463`); and the `core/` lock is not in sync with the WD-BRIDGE adapter
dev-dependency, so `cargo test` there rewrites `core/Cargo.lock` (out of scope) unless it is
reverted after the run — `--locked` refuses.

### Gate result

`ACCEPT --all: OK` — 22/22 flows, no `~` tolerated, every check the manifests name (the
per-flow run is in `/tmp/wd-gate-all.log`); fileio and roundtrip are green, so the bridge
regressed nothing else.

### Changelog entry

The root `CHANGELOG.md` is outside this task's file scope (the closer's scope is `docs/`);
the line to lift verbatim into its Unreleased / next version block:

> word-dom save preserves unmodeled package parts via the original-carrier merge bridge
> (`wo_ooxml::merge_package`, the X-CHART3-WIRE pattern hoisted); the carrier's modeled parts
> (comments, numbering, settings, charts) no longer shadow the session's edits on save.

## chart2 wire (X-CHART2-WIRE)

The three diagnosed causes from the chart-plane-2 plan, fixed on the local tree;
verified by `cargo test --lib` (ribbon-leptos, 380 tests), `cargo test -p
wo-renderer-wasm --lib` (574 tests) and `cargo clippy --workspace --all-targets --
-D warnings` (0 errors). Server base 0351723bf.

### What the dropdown toggles

`#chart-elements` (Chart Design tab) is now the house `Kind::Dropdown` — the
content-controls shape, not a split button (the port has no split-button kind). Eight
checklist items, each dispatching the SAME `chartElements` command; the item **id is the
element token** and the click site resolves it into the engine grammar `name` /
`name=on` / `name=off` (plus `all` / `none`), so each row toggles exactly one element:

`axes` · `axis-titles` · `title` (chart title) · `data-labels` · `error-bars` ·
`legend` · `trendline` · `up-down-bars`

Engine state is 8/8: `ChartElements::NAMES` is 8 tokens with `set`/`field_value` arms;
`axis_titles`, `error_bars`, `trendline`, `up_down_bars` were ADDED this leg (default
false — a fresh chart turns none of them on). `set_all`/`field` reflects drive the check
marks. Render leg: the chart builder paints what wo-chart's element support already
covers (axis titles follow `elements.axis_titles` + the advanced panel's title text,
data labels render per `elements.data_labels`); the newly-modelled elements are
model-true with honest evidence, never a fake paint.

### The two contract fixes

1. **`tight` wrapping lands.** `ChartWrapping::parse` accepts `square | tight` →
   `Square` (Word's Tight IS square wrap to the float layout), alongside
   `top-and-bottom` and `none|inline|behind-text`. Regression test: `tight` parses and
   the chart block's wrapping is set, status ok. The ribbon select's four options
   (`inline|square|tight|top-and-bottom`) now all land.
2. **`updateChartData` works on a fresh chart.** The ribbon no longer sends a hardcoded
   `,Q1,Q2 / Sales,…` table (which the engine's category-match check rightly refused
   against the seeded `Category 1..3 / Series 1 [10,20,30]`). Both `editChartData` and
   `updateChartData` send the chart's ACTUAL table, read back from the model
   (`chart_table`) — the same prefill the data dialog shows. Insert → update → model
   reflects, no category error.

### The object ctx menu's honest item states

Right-clicking swaps the whole menu by target: while the engine's selection is a chart
(read from the model's `charts[selected]` flag — the same truth the Chart Design tab's
`chartSelected` context follows), `context_menu::items_for` returns `OBJECT_ITEMS`
instead of the text `ITEMS`. One set at a time, as OO swaps its menus by target.

`OBJECT_ITEMS` (grouping distribute | arrange | data), every row riding the ribbon bus:

- `distributeHorizontally` / `Vertically` / `Rows` / `Columns` — honest `Err` from
  `ops::shapes`: one selected object is not enough to distribute and the engine has no
  distribute op yet. No no-op `ok`.
- `bringToForeground` / `sendToBackground` — the existing z-order float primitives.
- `chartDataTable` — opens the chart's data table via the model.

### Probe notes for the re-measure (X-CHART2-PROBE)

- The dropdown rows were probe-blockers only because the control was a button; with the
  dropdown live, all 8 rows should measure as MUTATE (or honest-refuse where the render
  leg is model-only).
- `chart.wrapping` variant `tight` should now be ok WITH a delta only if the chart
  wasn't already square (square is the default; `tight` maps onto it).
- `chart.update-data` bare click should now land: the update's categories match the
  chart's actual table.
- The 7 ctx rows need a SELECTED chart (seed via `#insert-chart`, click the chart) —
  otherwise `items_for(false)` shows the text menu and the rows never appear.

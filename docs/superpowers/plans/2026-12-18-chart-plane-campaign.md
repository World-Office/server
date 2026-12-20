# Chart Plane Campaign — X-CHART (the word app's object plane)

Status: **PLANNED 2026-12-18** · Queue: next after wo-page-wire (CLOSED) + Option C traefik (DONE)
Ledger target: **chart cluster — 19 rows (15 unmeasured L1)** — the largest remaining
unmeasured group after page closed.

## Why now

- **Biggest unmeasured cluster left**: `chart.*` = 19 rows, 15 with **no evidence** at all
  (`chart-elements`, `chart-type`, `chart.wrapping/width/height/3d-rotation/axes/
  axis-titles/chart-title/data-labels/error-bars/legend/trendline/up-down-bars` + siblings).
  The only other big group is ctx-* (73 L1 no-evidence), but those are *measured-not-shipped*
  by design (OO picture/chart ctx menu items WO deliberately doesn't ship — a product
  decision, correctly recorded); chart is a real *feature gap*.
- **Named deferral**: the 2026-12-15 agenda explicitly queues "chart (15) unproven rows —
  need object/chart plane work before any acts evidence exists. Queue after ctx: same probe
  pattern, larger surface build."
- **The renderer already exists**: `core/crates/wo-chart` (model 60KB + render 52KB/1447
  lines) renders onto the **same `wo_renderer::canvas::Canvas`** the word renderer's layout
  paints images/shapes with. Roadmap C1 (chart 3-D projection) **PASSES today** (48 render
  refs, stub gone). `sheet-leptos/src/charts.rs` proves the model+render integration pattern.
- **The ribbon-half already exists**: `ribbon/ops/chart.rs` wires 10 commands
  (`insertChart`, `chartType`, `chartElements`, `editChartData`, `updateChartData`,
  `chartWrapping`, `chartAdvancedSettings`, `chart3DRotation`, `chartWidth`, `chartHeight`)
  to engine ops with exhaustive contract tests; the Chart Design tab is fully specced.

## The gap (honest, measured)

The word app's chart is **configured-but-invisible**:

1. `insert-chart` only writes a `ChartModel` into a `Mutex<HashMap<u32,ChartModel>>`
   (`ops/chart.rs`) — **nothing renders it**. The docx model (`wo-ooxml::model::DocxBlock`)
   has exactly `Paragraph | Table | Image`; there is **no Chart block**. Layout never draws a
   chart; no `c:chart` parse/serialize leg in the word document.
2. The **Chart Design tab can never appear**: `spec.rs` gates it on
   `when: Ctx { field: "chartSelected" }`, but `Cond::eval` (`types.rs`) has **no
   `chartSelected` arm** → unknown field → `false` always. `RibbonContext` has no
   `chart_selected` field. Nothing anywhere sets it.
3. Result: all 10 chart commands answer `ok` and mutate a model nobody can see, the tab is
   unreachable-by-design, and the ledger honestly keeps 15 rows at L1 with no evidence.

That is precisely the "object plane work" the agenda deferred — and it's buildable now
because both halves (ribbon ops + wo-chart render) already exist and only want a bridge.

## Campaign shape (3 tasks, sequential, each independently gate-able)

Following the proven wo-page-wire pattern (probe → wire → ledger), but the wire task here
**builds the missing plane**, so probe measures *after* the plane exists, like page-probe
measured after girding — the chart probe needs a chart that renders and selects to act on.

### T1 — X-CHART-WIRE (server, strong worker) — build the chart object plane

Scope (smallest complete bridge, sheet-leptos is the reference pattern):

1. **Model**: add `Chart(DocxChartBlock)` to `wo-ooxml::model::DocxBlock` — a float like
   `DocxImage` (EMU size + anchor + wrap). Store the chart model *in* the block so
   `insert-chart` produces a real document block, not a side-HashMap. (The side-HashMap
   stays as the transient "current" during `edit-chart-data` round-trips, or is subsumed —
   decide in review; smallest correct change wins.)
2. **Render**: in `wo-renderer-wasm` layout, treat `DocxBlock::Chart` like `Image` for
   placement (`layout_as_float` already exists in `chart/mod.rs`) and paint it via
   `wo_chart::render(chart, canvas, rect)` — same `Canvas` the image leg uses. Fixture docx
   carries a `<c:chart>`-holding block OR the probe seeds one via `insert-chart`.
3. **Select + tab**: add `chart_selected: bool` to `RibbonContext` and a `chartSelected`
   arm to `Cond::eval`; when a chart block is clicked/tapped, set it (the shape-selection
   gesture in `canvas_bridge` is the pattern; a click on the chart's rect flips the flag). The
   Chart Design tab then appears exactly as OO's golden tabbar (which the existing
   `file_tab_first_and_chart_design_contextual` test already pins).
4. Optional-but-cheap if round-trip is close: parse `<c:chart>` in word document part
   (charts.rs parser exists for xlsx; a word-leg is L3-grade). **Not required for T1 gate.**

Gates (all RED-proven before dispatch, GREEN after):
- `cargo test -p wo-renderer-wasm -p ribbon-leptos` — new tests: chart block lays out as a
  float; `insert-chart` then `layout()` paints the chart rect on canvas; clicking it sets
  `chart_selected`; `visible_tabs_for` shows chart-design only when selected; the existing
  chart contract tests still pass unchanged.
- **WIRE re-probe**: a local-build acts probe (the T2 script, run early) must show a real
  chart block rendered and the Chart Design tab reachable after a click — proving the plane,
  not a fake. (The S-WIRE lesson: prod can't prove a new handler — local build only.)
- sweep / gaps / clippy unchanged (`gate/sweep.cjs`, `af-gate.sh`).

### T2 — X-CHART-PROBE (harness, fast worker) — acts over the real plane

Sibling of `census-page-acts.cjs` / `census-ctx-acts.cjs`, same discipline byte-for-byte:
byte-equal `woProbe("model")` baselines ~700ms apart + identical chrome fingerprint before
every action, ONE real user action per row, honest noop with a STATED reason, exact cleanup,
never save/print/navigate. Runs against a **local build** seeded with a chart-bearing fixture.

Rows (17 chart.* surfaces + the 2 sharing surfaces):
`chart`, `chart-elements` (preset sets on the panel), `edit-data` (dialog prefill+OK),
`update-data`, `chart-type` (gallery: column/bar/line/pie/area/…), `advanced-settings`,
`wrapping` (inline/square/…), `width`, `height`, `3d-rotation`, `axes`, `axis-titles`,
`chart-title`, `data-labels`, `error-bars`, `gridlines`, `legend`, `trendline`, `up-down-bars`
+ the Chart Design tab's 10 commands each acting on the selected chart.

Floors:
- every shipped chart command from `ops/chart.rs::OWNED` (10) has an acts entry;
- the census is rebuilt from a **live run** (never hand-edited),
- acked+mutated entries carry the `wo-chart-wire` tag for the ledger promotion.

### T3 — X-CHART-LEDGER (harness, fast worker) — promote from acts evidence

Extend `census/ledger/build.py`'s acts-merge helper (the `_merge_acts` family from
wo-l0-gaps/wo-page-wire — **extend, don't duplicate**) with a chart acts consumption:
mutated OR dialog → L2; wired+acked-but-view-only → L1→L2 via the proven L0→L1 wrinkle
(proven existence); honest noops/unreachables stay at their level with the measured reason.

Floors (re-pin to measured truth after the probe — the empty-diff-against-main gate quirk
means floors are verified **on the branch** and hand-finalized):
- `chart.*` rows: 0 unmeasured (19/19 evidenced);
- totals not lower than day-of-probe (544 rows), `L0` not grown;
- every promoted row carries the `wo-chart-wire` tag and a date-stamped evidence line;
- stale-evidence / coverage / test-no-parked / build.py OK.

## Sequencing, workers, and guardrails

- **Before dispatch**: RED-prove each gate against today's state (they must fail now: e.g.
  the chart-probe floor fails because 15 rows are unmeasured; the wire test fails because
  there is no Chart block and `Cond::eval` lacks the arm). `|| exit 1` on every heredoc'd
  python and report-marker greps matched to the file that actually contains them.
- **Worker split** (same as page): T1 on the stronger worker (server Rust + re-probe),
  T2 and T3 on the fast worker (harness measurement). `AF_AGENT_TIMEOUT_S=10800`, and the
  hang-gotcha prose from X-PAGE-PROBE (kill the http.server before the tool call returns
  **in the same call**; batch-commit probes every few rows).
- `scope` is a LIST with trailing slashes; `priority: "HIGH"` string; `./launch.sh --dry-run`
  before real; push branch+main to **both** remotes (codeberg needs
  `-i ~/.ssh/id_github -o IdentitiesOnly=yes`); pull-before-push; `git add -f` for
  `census/census/` artifacts; verify overlap with `git diff --name-only`.
- **Honest measurement only**: local build, never prod (S-WIRE lesson: prod cannot prove a
  new handler).
- **Stretch (NOT in this campaign)**: word `c:chart` docx round-trip (L3/L4 promotion),
  ctx chart-menu items, `wo-chart3d` UI polish (render exists; the 3-D *dialog* values being
  wired is in-scope of T1's `3d-rotation` command, already wired).

## Success criteria

- Chart Design tab appears on selecting a rendered chart in a LOCAL build (probe evidence),
  all 10 chart commands act on it, ledger `chart.*` 19/19 evidenced, 0 unmeasured, no L0.
- All three gates pass: wire (cargo test + re-probe), probe (live-run census),
  ledger (floors on branch). Hand-finalize when af's empty-diff quirk fires.

## Ref state at plan time

- server `leptos-port` = `6c03babc0` (origin + codeberg, clean); harness main =
  `6410272` (origin, clean); prod serves `6c03babc`.
- Ledger truth: 544 rows = L1 247 / L2 222 / L3 34 / L4 41 / L0 0; chart 19 rows,
  15 unmeasured L1.

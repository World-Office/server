# Gates — campaign knowledge notes

One section per campaign leg: what landed, what the controls actually do, and the
honest limits a re-probe should expect. Written by the finishing worker; read before
probing.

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

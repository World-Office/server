# Chart Plane II — X-CHART2 (the chart's menu, arrange + remaining elements)

Status: **PLANNED 2026-12-20** · Queue: next, directly after wo-chart-plane (CLOSED 3/3)
Ledger target: **chart 10 remaining L1 rows + 7 ctx chart-arrange rows** — the cluster the
fresh object plane just unblocked.

## Why this is next (measured, not estimated)

wo-chart-plane closed the chart cluster 19/19 **evidenced**, but only 8 rows promoted to L2.
The probe recorded exactly *why* the other 10 stayed L1 — and all of them trace to **three
concrete, buildable causes**, not product ceilings:

1. **`#chart-elements` is a direct button, not a dropdown.** OO's `Chart elements ▾` is a
   split-button whose menu holds the element toggles: axes, axis-titles, chart-title,
   data-labels, error-bars, legend, trendline, up-down-bars. The probe found **one** button
   that fires `chartElements` (a single toggle-all op) — so **8 rows** were recorded
   "unreachable-with-reason: `#chart-elements` is NOT a dropdown". A split-button with a
   checklist menu is the surface. **Engine state is split 4/4** (verified): `ChartElements`
   has exactly `title, legend, axes, data_labels` with `set(name, on)` / `field_value(name)`
   — those 4 need **UI only**. `axis-titles`, `error-bars`, `trendline`, `up-down-bars` have
   **no engine state at all** — they need a field on `ChartElements` (+ `NAMES`/`set`/`field_value`
   arms) before the menu entry can do anything. `wo-chart` render already draws trendlines
   and error bars for the sheet app, so the model+render precedent exists.
2. **`chartWrapping` acked but didn't mutate** — picked `tight` on `select#chart-wrapping`,
   status `chartWrapping ok`, model unchanged. A real bug: the op answers ok without landing
   the value (the same class of bug attempt 2 fixed for the ribbon chart module). One row.
3. **`updateChartData` fails on a fresh chart** — "the update's categories (Q1, Q2) don't
   match the chart's (Ca…". The edit-data dialog's prefill disagrees with the default chart's
   categories, so the round-trip Update can never succeed on an inserted chart. One row, a
   real correctness bug.

Plus the plane's dividend: **7 ctx rows are newly reachable** — distribute-horizontally /
-vertically / -rows / -columns, bring-to-foreground, send-to-background, chart.datatable.
These are OO's *object* context menu (shown when a chart is selected), and the ctx menu
(`context_menu.rs`, 16 shipped `ITEMS`) is a single flat list today. The chart click gesture
(`select_chart_at`) already produces the `chartSelected` context — the ctx menu just needs
an object-target variant. `shapes.rs` already owns `bringForward`/`sendBackward`/
`alignObjects`/`groupObjects` as the arrange primitives.

## Campaign shape (3 tasks, serial, same proven pattern)

### T1 — X-CHART2-WIRE (server, strong worker) — the dropdown, the two bugs, the object ctx menu

1. **Chart elements split-button**: `#chart-elements` becomes a split button — the main
   action keeps today's `chartElements` behaviour; the ▾ opens a checklist menu with 8
   entries (axes, axis-titles, chart-title, data-labels, error-bars, legend, trendline,
   up-down-bars). First add the 4 missing fields to `ChartElements` (axis_titles,
   error_bars, trendline, up_down_bars — with `NAMES`/`set`/`field_value` arms, default
   false) so every entry has state; then each entry dispatches an engine op calling
   `ChartElements::set`. Follow the house dropdown pattern (the Size / Margins / Columns
   menus from X-PAGE-WIRE; `#page-size` is the proven split-button shape). Keep the ribbon
   chart contract tests green and add one contract per new entry.
2. **`chartWrapping` acked but didn't mutate — a UI/engine contract mismatch (diagnosed).**
   `select#chart-wrapping` offers `inline | square | tight | top-and-bottom` (spec.rs
   ~3418) but `ChartWrapping::parse` (chart/mod.rs ~101) accepts only
   `square | top-and-bottom | none|inline|behind-text` — **`tight` is rejected**, so the op
   honestly errors and nothing lands. Fix: add the `tight` arm to `parse` (maps to `Square` —
   Word's Tight is square wrapping to the float layout) so the option list and the engine
   agree. Regression test: pick `tight` → block `wrapping` is set, status ok.
3. **`updateChartData` fails on a fresh chart — a hardcoded prefill (diagnosed).** The
   default chart seeds `Category 1..3` / `Series 1 [10,20,30]` (chart/mod.rs ~270) but the
   ribbon's `updateChartData` sends a hardcoded `,Q1,Q2 / Sales,15,25` table
   (ribbon/ops/chart.rs ~99) — the engine's category-match check rightly rejects it.
   Fix: `updateChartData` sends the chart's *actual* table (the same prefill `editChartData`
   reads). Test: insert chart → update data → model reflects, no category error.
4. **Object context menu**: when `chartSelected` is true, right-click offers the object menu
   (distribute rows/columns/horizontally/vertically, bring to foreground, send to background,
   chart data table) alongside/replacing the text items — the ctx menu gains a
   target-aware item set. `bring-to-foreground`/`send-to-background` map to the existing
   z-order primitives; distribute/data-table are OWNED commands with honest Err where the
   engine can't act yet.

Gates (RED first, GREEN after): `cargo test --lib` ribbon-leptos (existing chart contracts
+ new ones), clippy `--workspace -D warnings`, a local-build re-probe showing the dropdown
opens with all 8 entries and the object ctx menu appears on a selected chart.

### T2 — X-CHART2-PROBE (harness, fast worker) — re-measure the 10 chart rows + 7 ctx rows

Sibling of `census-chart-acts.cjs` (reuse its seeding: `#insert-chart` → click to select →
Chart Design tab). Same discipline byte-for-byte. Acts: the 8 element toggles via the new
dropdown, wrapping on a fresh chart, edit-data round-trip, and the 7 ctx items via
right-click on the selected chart. Tag `wo-chart2-wire`. Honest noop + reason for anything
the plane still can't do.

Floors: ≥17 tagged entries; every new dropdown entry has an act; every ctx object item probed.

### T3 — X-CHART2-LEDGER (harness, fast worker) — promote from the new evidence

Extend the existing chart acts merge in `build.py` to also consume `census-chart2-acts.json`
(extend, don't duplicate). Promote mutated/dialog → L2; acked surface → L1 stays with
evidence. The 10 "documented gap (unreachable-with-reason)" rows must be **re-judged** — the
reason is now false once the dropdown exists, so their evidence must be replaced, not
appended. Floors: chart 19/19 evidenced, L1 chart ≤ 4, 544 rows, L0 = 0.

## Sequencing + guardrails

**Step 0 (harness, before dispatch — the post-wire landing pattern):** prod now serves the
chart plane (`deploy-freshness: ok — prod serves 6663c774`). Per the proven rule, that is an
evidence *strengthening*, not a re-scoring: extend the chart acts merge in `build.py` with a
durable `prod-bundle confirmed (<date>, deploy-freshness green at 6663c774; …)` note on the 19
chart rows (never one-off ledger.json edits), then functionally verify on prod with playwright
(DOM surface: insert a chart → Chart Design tab appears, a chart block is painted) before
claiming "prod confirmed". Levels untouched.

Identical to wo-chart-plane (same launch scaffold, renamed): cascade strong-first on WIRE,
AF_AGENT_TIMEOUT 10800, hang-gotcha prose, local-build-only, `--dry-run` first, push both
remotes on the server, `git add -f` for `census/census/` artifacts, hand-finalize LEDGER on
the af empty-diff quirk (proven recipe: cherry-pick → `build.py` → 3 checks → commit → push).

Learnings applied from wo-chart-plane: attempt 1 on glm-54 may hit the 120-turn cap on a
big build — the WIRE here is **smaller** (a menu + two bug fixes + a ctx variant; no new
block type, no renderer change), so the cap is less of a risk.

## Success criteria

- Chart elements dropdown opens with 8 toggles, each mutating the model; wrapping lands;
  edit-data round-trips; object ctx menu appears on a selected chart.
- Ledger: chart L1 10 → ≤4, 7 ctx rows evidenced, 544 rows, L0 = 0, all gates green.

## Ref state at plan time

- server `leptos-port` = `0351723bf` (= origin = codeberg; chart plane + this plan in the tree).
- harness main = `c5cc038` (= origin). **Prod = `6663c774` — CURRENT** (owner/CI deployed the
  chart plane; `deploy-freshness` green). Step 0 below applies.
- Ledger truth: 544 = L1 241 / L2 228 / L3 34 / L4 41 / L0 0; chart 19 rows (11 L1 / 8 L2).

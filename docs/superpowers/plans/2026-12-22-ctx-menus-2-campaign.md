# Campaign plan: wo-ctx-menus-2 (X-CTX2) — the context menu earns its evidence

Measured 2026-12-22 on `53c3b5a94` (server) / `1468b6b` (harness), after
X-CHART3 closed. Ledger row-scan: 544 rows, L0 0, L1 232, L2 220, L3 51,
L4 41 (the ledger's own `totals` field reads 226/233/52/33 — a skew
between the field and the row scan that the LEDGER task must close; the
row scan is the gate truth, as it was for chart3).
The ctx cluster is the biggest unproven block: 115 rows — **L1 102 /
L2 12 / L3 1**, and of the 102 L1 rows **66 carry no evidence reason at all**
while 33 say "WO surface elsewhere: leptos #ctx-menu does not ship this".
Every number below is a measurement from the committed ledger.

## Why this campaign

The right-click menu ships a real, honest surface (`#ctx-menu[role=menu]` →
`button.ctx-item[data-ctx=<command>]`, 27 `CtxItem::Cmd` entries across the
text and object menus, dispatching through the same bus as the ribbon →
engine → the honest UNAVAILABLE register). The wo-ctx-menus campaign
(2026-12-15) probed the then-11 items: 2 act, 3 open dialogs, the rest are
honest noops with measured reasons. But 33 ledger rows say the op exists
ELSEWHERE and the menu just doesn't ship the item — and 66 more rows have
no reason recorded at all. The promotion machinery is now proven three
times over (chart-acts, chart2-acts, chart3-acts merges in build.py).

The cheapest big win in the ledger: **8 chart element rows** (legend,
gridlines, chart-title, axis-titles, data-labels, error-bars, trendline,
up-down-bars) — their op is `chartElements`, which just went **L3** on the
ribbon, and `OBJECT_ITEMS` (the chart-selection menu) ships none of them
(grep = 0, measured). Extending it with the 8 toggles rides proven ops.
A second, cheaper win the ledger misses: the text menu ALREADY SHIPS
`alignLeft`/`alignCenter`/`alignRight` and the Arrange pair
(`bringForward`/`sendBackward`, the X-CTX-WIRE comments in
context_menu.rs:103-124) — those rows' "does not ship this" reasons are
STALE, so the probe alone can promote them. Then the true wire targets
where ops exist and items don't: `align-justify`, `merge-shapes`, the
wrap rows via `chartWrapping`, `editChartData`, `updateChartData`,
`accept-change`/`reject-change`, `insertCaption`, `editHeader` — each
wired only where the op exists.

## Scope — the honest minimum

**In:** extend the ctx menus with items that dispatch EXISTING registered
ops (the worker greps the ops registry — spec.rs ids + ops/*.rs exec arms —
and wires what exists; nothing invents a command). Check-state for toggles
(the proven `aria-checked` dropdown pattern from `#chart-elements`).
Target-scoped item sets chosen by the engine's selection, the way
`OBJECT_ITEMS` already gates on a selected chart. Then measure: every
shipped item probed on its right target (text, chart, table, image,
revision) with acts evidence, and every L1 ctx row that stays behind gets
its honest measured reason.

**Named deferrals (never silently faked):** vertical align (no op exists:
align-top/middle/bottom are not in the registry), the clipboard trio's
secure-context blocker (cut/copy/paste on plain http — measured, standing),
image-only ops (save-as-picture, replace-image, crop, actual-size,
convert-to-shape — no ops), remove-link/copy-hyperlink-address (no ops),
content-control settings (no ops), edit-points/edit-wrap-boundary (no
ops). Each gets its reason recorded — a named deferral, not a silent gap.

## Tasks (serial: WIRE → PROBE → LEDGER, cascade glm-54 → glm-flash)

1. **X-CTX2-WIRE** (wo-server) — the menu surface: extend `OBJECT_ITEMS`
   with the 8 chart element toggles dispatching `chartElements` with the
   element token (identical commands to `#chart-elements`' dropdown items,
   so the proven ops carry them) + `editChartData` + the wrap rows via
   `chartWrapping`; add `align-justify`, `merge-shapes`,
   `accept-change`/`reject-change`, `insertCaption`, `editHeader` items
   where the ops exist. Toggles carry `aria-checked` reflecting the model
   (the proven dropdown pattern). Every item NOT shipped (no op) is named
   in the module doc as a deferral. Do NOT re-wire what already ships
   (align trio, Arrange pair, the chart object rows). Gate legs: cargo
   test --lib, the context-menu tests extended for the new items, clippy,
   the register sweep, and structural RED→GREEN floors (measured on the
   base: `OBJECT_ITEMS` contains none of the 8 element tokens; no
   `alignJustify`/`mergeShapes`/`acceptChange` CtxItem exists).
2. **X-CTX2-PROBE** (wo-harness) — the measurement: build
   `census/census/census-ctx2-acts.cjs` in the house probe style. For every
   ledger ctx row: seed its target (text selection, inserted chart,
   table, image, hyperlink, revision), open the menu (real right-click AND
   the selection-preserving contextmenu-event variant — the wo-ctx-menus
   finding), dispatch the row's `data-ctx` item if shipped — INCLUDING the
   already-shipped align trio and Arrange pair whose ledger reasons are
   stale — and record `mutated:` / `dialog:` / `noop:` with the measured
   reason; for rows with no item, record the honest reason (no op /
   secure-context blocker / unshipped deferral). Floors: all 115 ctx rows
   measured (shipped items get verdicts, unshipped get reasons), ≥14 rows
   mutated-or-dialog (the 8 element toggles + edit-data + align × 3 +
   justify at minimum, riding proven or shipped ops), the artifact
   `census/census/census-ctx2-acts.json` tagged `wo-ctx2-wire`, dist mtime
   > HEAD, zero page errors.
3. **X-CTX2-LEDGER** (wo-harness) — the promotion: build.py gains the ctx2
   acts merge (the proven pattern, gated on `via: 'wo-ctx2-wire …'`):
   rows whose probe entry is mutated/dialog promote L1→L2 with the acts
   evidence line; noop/unshipped rows get their RE-JUDGED honest reason
   replacing the empty or "surface elsewhere" placeholder (including the
   stale already-shipped rows — align trio, Arrange pair); chart rows and
   every other tier must not regress. **Also close the totals-field skew**:
   the ledger's `totals` field must equal the row scan (today: field
   226/233/52/33 vs rows 232/220/51/41 — fix the computation, never the
   rows). Floors: 544 rows, L0=0, ctx L2 ≥ 29
   (base 12 + the probe's 17 measured acting rows; the 2026-12-15 agenda's 39
   was a stale premise — recalibrated 2026-12-22 after three identical honest
   merges landed 29), **every ctx L1 row
   carries non-empty evidence** (66 empty today — RED), ≥10
   `wo-ctx2-wire`-tagged rows, the three checks green, deterministic
   rebuild, GATES.md note.

## RED proofs (measured on the base today)

- ctx L2 = **12 < 39** (the promotion floor).
- ctx L1 rows with empty evidence = **66 > 0** (the re-judge floor).
- `census/census/census-ctx2-acts.json` — **does not exist**.
- `OBJECT_ITEMS` element tokens: grep for legend/gridlines/chart-title/
  data-labels/error-bars/trendline/up-down-bars/axis-titles in
  `context_menu.rs` = **0**.
- No `alignJustify` / `mergeShapes` / `acceptChange` / `rejectChange`
  CtxItem in context_menu.rs = **0** each (the align TRIO already ships —
  those rows' ledger reasons are stale, not the code).

## Standing discipline (carried from every prior campaign)

Worker prose carries: DO NOT push — af merges; commit progress often;
`/usr/bin/python3`; `fuser -k <port>/tcp` never `pkill -f`; no pinned
ports; the live-DOM boot sequence (status `ready|engine` →
`woSetEditMode(true)` → the right tab); honest measurement on LOCAL
builds only; `git add -f census/census/`; gates `cd "$(git rev-parse
--show-toplevel)"`; one probe run per tool call; plan pushed BEFORE
launch; the build.py determinism note (day-scoped date stamps — the
worker quotes same-day shas only).

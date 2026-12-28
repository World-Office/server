# wo-ribbon-height (X12) — close the +26px ribbon drift: oosurface 0/10 → 10/10

Written 2026-12-28 on main @ c6b53f68e. Seeded ONLY by measured artifacts — every
number below is quoted from a file that exists today (harness
`/home/weiss/git/World-Office/wo-test-harness`, server
`/home/weiss/git/World-Office/server`). This is X12 of the completion roadmap's
owner track (`server docs/superpowers/plans/2026-12-24-completion-roadmap.md`,
§"X12 wo-ribbon-height — the +26px ribbon drift (oosurface 0/10 → 10/10)"), the
first campaign after X11-AUDIT closed the completion block. The audit's rule
stands: a red gate is a FINDING, recorded, never loosened — this campaign FIXES
the code so the gate passes honestly, and never re-tiers by hand.

## The measured base (floors derive from this, never inherited)

| what | measured value | artifact (greppable) |
|---|---|---|
| The finding | oosurface **0/10 tabs PASS against a floor of 10/10** — the results file records the floor itself: `"floor": "10/10 — MEASURED FAIL (height finding), recorded"`; capture rc 0 (the capture is healthy, the app is what fails) | `wo-test-harness census/ledger/complete-gate-results.json` → `.gates.oosurface` (measuredAt 2026-12-28T18:56:32Z, basis "merged HEAD 0dc617cb9 (harness) / server c188d4d47") |
| The uniform finding | on EVERY one of the 10 tabs, verbatim: `height: WO ribbon ends at 142px, OO toolbar at 116px (+26px of document space)` — one root cause, not ten | same file, `.gates.oosurface.tabs[*].finding`; per-tab verdicts `census/ledger/complete-gate-logs/oosurface-verdicts/verdict-<tab>.json` |
| Height pairs | all 10 tabs measure `height: [116, 142]` — OO toolbar bottom 116px (the committed golden), WO ribbon-page bottom 142px | verdict-*.json `.height`; the golden itself: `server apps/web/apps/ribbon-leptos/gate/oosurface/groups-oo-golden.json` — home toolbar `{x:0, y:0, w:827, h:116}` |
| The pass bar | the scorer fires the finding only when `wo_bottom - oo_bottom > 6` (`if wo_bottom is not None and wo_bottom - oo_bottom > 6:`) — so the gate's own pass bar is **WO ribbon bottom ≤ 122px** at OO's 116; the app's own index.html pins the same number in prose: "`.panel's outer height (content + padding) must stay ≤ ~90 so the document starts no lower than OO's (gate: panel bottom ≤ 122)`" | `server apps/web/apps/ribbon-leptos/gate/oosurface/diff.py:263-265` (height consumed at `:156-159`); `server apps/web/apps/ribbon-leptos/index.html` (`.panel` rule comment) |
| A measured-good state existed | the harness's own gate bible records the PRE-drift pass state: `PASS = coverage reports, 0 findings; 8 tabs at 100%, ins/review 93% (1 missing each — declared, in-spec), height [116, 108]` — WO's ribbon used to end at **108px, ABOVE OO's 116**; 142 is a regression from a measured-good 108, not an unscaled bar | `wo-test-harness knowledge/GATES.md:24` (§"Command strings") |
| Rows | the drift is per-row height, NOT an extra row: verdict-home.json records `"rows": [2, 2]` (OO 2 / WO 2); the older 1600px census agrees (`OO_ROWS=2`, `WO_ROWS=2`) | `verdict-home.json` `.rows`; `server apps/web/apps/ribbon-leptos/MEASUREMENTS.md` (machine-readable summary) |
| Coverage (must not regress) | home/draw/layout/links/protect/view/plugins/ai **100.0%**; ins **92.86%** and review **92.86%** — exactly 1 declared missing each, in-spec | `complete-gate-results.json` `.gates.oosurface.tabs[*].coverage/.missing`; COMPLETE-GATE.md:20 |
| Extra-live baseline (must not grow) | per-tab WO-only controls: home 6 · ins 6 · draw 12 · layout 9 · links 7 · review 3 · protect 0 · view 7 · plugins 12 · ai 0 — **62 total**, the ceiling this campaign may not raise | `complete-gate-results.json` `.gates.oosurface.tabs[*].extra` |
| Guard ladder (green on the audit, must stay green) | fullframe `fullframe-diff: OO 827x1064 == WO 827x1064 · sampled 1553 px (masked 2 region(s)) · match 97.0% (tolerance 40)` rc 0 at `--min 90`; ribbon gaps `GAPS 0 of 207 controls (ok 160)` rc 0; spec `gen-ribbon-spec: up to date (12 tabs, 56 groups, 217 controls)` rc 0; ai-roundtrip ALL PASS | `wo-test-harness census/ledger/COMPLETE-GATE.md:18` (gaps) + `:19` (spec) + `:21` (fullframe) + `:22` (ai-roundtrip); emitter `census/ledger/complete-gate-emit.py:81-91` (parses `capture rc=`, `fullframe rc=`, `gaps rc=`, `spec rc=` from the run log) |
| The ledger (untouched by this campaign) | 544 rows, totals L0 0 / L1 0 / L2 171 / L3 151 / L4 222; terminal block all true (L1_zero, still_lost_deferred, totals_eq_scan, deploy_green) | `complete-gate-results.json` `.ledger` + `.terminal`; `census/ledger/ledger.json` |
| How the gate measures | `capture.sh` trunk-builds `apps/web/apps/ribbon-leptos`, serves `dist`, runs `wo-local-capture.cjs --tag demo827-de-DE` at the OO census width **GEO_W = 827**, and merges the committed OO golden (`oo.json`, `groups-oo-golden.json`, `styles-oo-golden.json`); the WO side of the height pair is the rendered box of `section.ribbon-page.active` (fallback `#toolbar section.panel`) — `panel.y + panel.h` | `server apps/web/apps/ribbon-leptos/gate/oosurface/capture.sh`; `wo-local-capture.cjs:21` (`const GEO_W = 827`) and `:70-84` (`panel = box(section)`); scorer `score-tab.sh <outdir> <tab> [--min-coverage N]` exits 0 iff no finding and coverage ≥ N |

Seed gap, stated plainly: the verdicts record only the panel-bottom PAIR and the
row count — there is no measured per-control histogram of WHICH row padding or
control height contributes the +26px. The WIRE task therefore derives the exact
box-model culprit from the live DOM (the gate measures `section.ribbon-page.active`,
so the culprit is directly inspectable in the same capture), while the FLOOR stays
the gate's own measured bar: 10/10 tabs, WO ribbon bottom ≤ 122px, coverage and
extra-live baselines held. No invented pixel budget appears anywhere below.

## Campaign shape (WIRE → PROBE → LEDGER, strictly serial)

One root cause in one file cluster (`apps/web/apps/ribbon-leptos/` box model), so
ONE WIRE task; then a fresh measurement on the merged dist; then the knowledge
register. One worker (glm-flash, **mcp OFF** — af 0.7.3 crashes when an MCP
memory-export dumps into a worker log). Serial chain: PROBE measures the merged
WIRE; LEDGER records PROBE's artifacts.

### X12-WIRE (server, WIRE, glm-flash)

Fix the ribbon row's box model so `section.ribbon-page.active` ends ≤ 122px at
the 827px census width on all 10 tabs — landing the measured-good [116, ≤116]
state GATES.md:24 records, not a tolerance-riding 122. The surface is the app's
own box model, already half-named in the tree: `index.html`'s `.panel` rule
(`min-height:84px; padding:2px 10px 0`) plus the per-command module stylesheets
`styles/ops-*.css` that set control heights/row paddings (the roadmap: "control
height, row padding, and the tab-bar row count — verdict records rows: [2, 2]
for both, so the drift is per-row height, not an extra row").

Author the house gate **`gate/oosurface/height-floor.sh <outdir>`**: ONE
`capture.sh` run into `<outdir>`, then `score-tab.sh <outdir> <tab>` for all 10
tabs (home ins draw layout links review protect view plugins ai), printing a
greppable `HEIGHT-FLOOR` summary line per tab plus the final
`HEIGHT-FLOOR PASS n/10`. No new scorer logic — it composes the existing
capture/score pair, so a fix can only win by moving the rendered DOM.

Floor (hard, accept-gated): **HEIGHT-FLOOR PASS 10/10**; every verdict
`ok: true` (zero findings — the height finding is the only one firing today);
per-tab `height[1] ≤ 122`; coverage floors held (100% on the eight, ≥ 92.86%
ins/review); extra-live counts ≤ the measured baseline (62 total, per-tab
ceilings in `complete-gate-results.json`); `rows` stays `[2, 2]`-shaped (no
extra row invented to duck the height finding); guards green: fullframe
`--min 90` ≥ 90, ai-roundtrip ALL PASS, `gaps.sh` DEAD 0, `gen-ribbon-spec.mjs
--check` clean, `cargo test --lib` green in the crate (not a root workspace
member — cd in). Zero extra-live controls may be introduced to win it.

### X12-PROBE (harness, PROBE, glm-flash, deps [X12-WIRE])

Re-run the height gate against the MERGED server main (the audit measured
server c188d4d47; the probe measures what af actually merged) and land fresh
artifacts: run the server tree's `gate/oosurface/height-floor.sh` (read-only
server runs, the X11-AUDIT precedent; `flock /tmp/wo-trunk.lock`), vendor the
10 verdicts into `census/ledger/ribbon-height/verdict-<tab>.json`, compose
`census/ledger/ribbon-height/ribbon-height-results.json` in the audit's
`gates.oosurface` shape (captureRc, passTabs, of, tabs[], floor), and write
`knowledge/RIBBON-HEIGHT.md` — the before/after register (audit 0/10 at
[116,142] → fresh n/10 at the measured pairs, per-tab table, artifact paths,
the verbatim audit finding quoted once as the "before").

Floor: **passTabs 10 of 10** in the fresh results; every vendored verdict
`ok: true` with `height[1] ≤ 122`; coverage floors + extra baselines identical
to X12-WIRE's; `capturedAt` strictly AFTER the audit's measuredAt
(2026-12-28T18:56:32Z — a stale re-vendor of the audit's own verdicts is a
blind probe, the X7-PROBE lesson); RIBBON-HEIGHT.md carries the fresh per-tab
table generated from the vendored verdicts, no hand-copied numbers. Below
10/10: STOP-and-report with the verdicts — never loosen silently.

### X12-LEDGER (harness, LEDGER, glm-flash, deps [X12-PROBE])

Record the closure in the knowledge register and prove the ledger untouched:
refresh the stale expectation lines in `knowledge/GATES.md` §"Command strings"
(the oosurface comment still promises `height [116, 108]` — replace with the
fresh measured pair and the 207/217 controls/spec counts COMPLETE-GATE.md:18-19
recorded as growth), append the X12 entry to `knowledge/GATES.md` and
`knowledge/INDEX.md` pointing at `census/ledger/ribbon-height/`, then re-run
the four ledger truth guards — `census/ledger/build.py`,
`coverage-check.py`, `test-no-parked.py`, `stale-evidence.check.py` — green
with the ledger UNCHANGED (544 rows, L0 0, L1 0: the ribbon height was a GATE
finding, never a ledger row, so a row-count change here is a defect, not a
win).

Floor: truth guards all green; ledger totals byte-stable at 544 / L0 0 / L1 0;
GATES.md carries the fresh height pair + `census/ledger/ribbon-height/` paths;
INDEX.md carries the X12 block; no verdict in the vendored register was
loosened (the probe gate's floors re-checked against the vendored artifacts).

## Sequencing and conflict discipline

- X12-PROBE deps [X12-WIRE]; X12-LEDGER deps [X12-PROBE] — strictly serial:
  PROBE measures the merged WIRE, LEDGER records PROBE's artifacts.
- Serial, not parallel, even though it is one task per step: the trunk build
  under `flock /tmp/wo-trunk.lock` is shared with any concurrent campaign, and
  the ledger-writing serialization rule applies to X12-LEDGER's truth-guard
  runs.
- Every task: plan doc committed and pushed BOTH remotes before launch
  (`scripts/push-mirrors.sh`); workers never push — af merges.

## Known traps to carry into the task prose

- The tolerance is `> 6` px (`diff.py:263`): a fix that lands 121px "passes"
  while the measured-good state is ≤ 116 — the floor is the gate's own 10/10
  with the height pair moving to ≤ 122, and the plan's intent is the 116 line.
- Winning by HIDING controls is the classic cheat: collapsing a row or pushing
  buttons behind the Mehr overflow changes coverage/extra/rows, all of which
  the accept re-checks against the audit baselines. `rows` must not change.
- The scorer hard-fails on a viewport mismatch (`diff.py` raises SystemExit when
  the OO golden viewport ≠ the WO capture viewport) — never "fix" the height by
  moving the viewport or the measure; `wo-local-capture.cjs` pins GEO_W = 827.
- The statusbar is `position:fixed` OUT of `#toolbar`'s flow precisely so the
  document-start line stays honest (index.html:12-14); do not re-flow the
  status bar or the file-menu overlay into the toolbar to absorb the 26px.
- `styles/ops-font.css` carries a 1600px-era 4-column Draw grid that index.html
  already neutralises with `!important` at the census width — module
  stylesheets are in scope only with a fresh capture proving no coverage/row
  regression on draw (draw's extra baseline is 12, the joint-highest).
- Worktree gate discipline: `flock /tmp/wo-trunk.lock` around trunk builds;
  the probe verifies it measured the merged dist (server checkout on main,
  `height-floor.sh` present on main), never a stale worktree.
- af 0.7.3 mangles brace-bearing accept strings into syntax errors — every
  accept below is brace-free if/then/fi; the per-tab baselines live in the
  campaign's `gates/x12-height-check.py` / `x12-probe-check.py` /
  `x12-ledger-check.py`, called by absolute path.
- `/usr/bin/python3` only for gate scripts; no `${...}` unescaped in accepts
  (af runs gates via `sh -c`).

## Out of scope (named)

- The other three owner-track campaigns: X13 wo-roundtrip-honest (3 named
  regressions + the runner default), X14 wo-depth-walkers (leptos-native word
  walker + bounded slide/pdf), X15 wo-v1-readiness (the re-emit + verdict) —
  X12 touches none of their surfaces; X15 will re-emit the oosurface block
  fresh from whatever HEAD holds, so X12's job is to make that emission green.
- The declared ins/review missing controls (1 each) and the 62 extra-live
  controls: coverage is IN-SPEC per the audit; this campaign changes none of
  it. Widening coverage or killing extras is a census campaign's job, not a
  box-model fix's side effect.
- `styles/ops-*.css` visual restyling beyond the box model: no font/color/
  spacing sweeps — the fullframe pixel gate (match ≥ 90, sampled against the
  OO golden) punishes any drive-by restyle.
- The ledger: 544 rows stay as they are. The ribbon height was never a ledger
  row; X12-LEDGER only refreshes knowledge + proves the invariants.

# wo-app-sheet (X8) — drive the sheet ribbon to spec parity, then census → acts → ledger

Written 2026-12-28 on main @ dd2355684 (harness main @ 5d95fb6). Seeded by the
measured ribbon census in `wo-test-harness/census/ledger/sheet-ribbon-leptos.json`
(CM-SHEET-PRES artifact): the sheet-leptos live bar keeps **49/67** of its own
editor-common ribbon spec — **73.1% presence**, the highest of the unfixed fleet
(presentation 18%, visio 58.3%; pdf was 15.8% until X7 drove it to 57/57) but
still far from the word standard, with a loud placement debt: **33** live
controls sitting on tabs the spec does not name, **34** extra-live controls no
spec row claims, **18** spec controls with no live pairing, and **1 silent
ack** (a defect, not a gap). This is X8 of the completion roadmap
(2026-12-24-completion-roadmap.md §X7–X10, the fleet block): *"X8 wo-app-sheet
… same shape, per-app censuses already reconcile at L2 — the campaigns drive
them to the word standard."*

## The measured base (floors derive from this, never inherited)

Every number below is read out of `census/ledger/sheet-ribbon-leptos.json`
(`summary` + `findings[]` + `perTab[]`), the vendored spec
`census/ledger/specs/spreadsheet-ribbon.ts` (817 lines, sha256
526c2823e26d51831dd74a504fe421a4f7b27e93b1df7468693a61c301f99d2c pinned in the
artifact, sourced from editor-common @ c9855777), the ledger row
`census/ledger/ledger.json` feature `sheet.ribbon.leptos` (level 2, cluster
nondocx, kind conformance), the sheet effect cohort
`apps/web/apps/sheet-leptos/gate/effect-results.json`, and the parity register
`apps/web/apps/sheet-leptos/gate/register.json`.

Census `summary`: specControls **78**, specVisible **67**, specContextual
**11**, present **49**, absent **18**, shared **1**, placement **33**,
presentPct **73.1**, liveControls **82**, extraLive **34**, clicked **75**,
ackedOk **51**, refused **23**, silent **1**, ackOkPct **68**,
missingSpecTabs `[]`.

Per-tab (spec → live): home **25/28** (the only spec tab the app renders at
all), insert **10/18** (`visible: (ctx) => ctx.isEditMode`, spec
spreadsheet-ribbon.ts:286 — no live tab), layout **10/11** (same gate, spec
:470 — no live tab), formula **4/10** (no live tab), datatable **0/0**
(contextual: the spec itself hides it, `visible: () => false` — "Shown when a
table is selected — toggle via context when ready", spec :708; scored 0 by
the census's declared divergence, exactly like pdf's WOPI-gated cloud tab).

The 18 missing controls, by bucket (the fix surface):

| bucket | rows | fix surface |
|---|---|---|
| formula (3 groups) | 6 | defined-names name-manager + create-from-selection, formula-auditing trace-precedents + trace-dependents, calculation calcAutomatic + calcManual — the six controls the app never rendered; the defined-names and calc-mode planes are real engine questions, the audit-arrow planes are honest refusals until real |
| insert (6 groups) | 8 | insert-table, insert-picture, online-pictures, insert-shape, insert-link, insert-header, insert-footer, insert-icons — unwired planes answer HONEST refusals (house rule: a silent stub is a defect); the control itself must exist at the spec tab/group/id/command |
| home (3 groups) | 3 | clipboard format-painter, styles cell-styles, cells format-cells — the engines they drive (paint-format, the style gallery, the format dialog) already exist in parts (gate/number-format.cjs, gate/cond-format.cjs are proved) |
| layout (1 group) | 1 | sheet-options headings (checkbox) — gridlines is already proved at gate/gridlines.cjs; headings is its sibling |

Plus the reconcile surface: **33 placement** findings (controls that exist but
live on tabs the spec does not name — cut/copy/paste/find/replace on live tab
`edit`, insert/delete-cells + sum + the sort family on live tab `data`,
margins/orientation/size/gridlines on live tab `view`, the chart + sparkline
inserts on live tab `edit`, the sheet verbs on live tab `sheets`), **1 shared**
finding (spec formula/func-sum served by cmd-sum, already paired to home/sum),
**34 extraLive** (the file-tab extras cmd-new/cmd-save/cmd-export-ods/
cmd-export-pdf, the data-tab sort/insert/delete/min/max/filter/validation
family, the sheets-tab verbs, the view-tab zoom/col-width/row-height family,
undo/redo/group on edit). The live bar is
`apps/web/apps/sheet-leptos/src/ops.rs:2190 bar_tabs()` — 6 tabs
(file/home/data/sheets/view/edit at ops.rs:2193/:2204/:2243/:2271/:2287/:2304)
/ 82 live controls (the census's "6 tabs / 82 controls" gate check), with
`ops.rs:2419` asserting `dispatched.len() >= 60`; the shell contract is
`core/crates/wo-editor-shell/src/app_frame.rs:187 BarTab` / `:196 BarControl`
/ `:270 bar_commands`, and `CommandBus::audit` enforces bar≡bus ownership —
both grow together (the X7 pdf precedent: ship the spec ids VERBATIM as
`cmd-<spec-id>` so the probe's id-first join pairs them and the ALIAS table's
judgment-call renames retire).

One honest-defect fix the census surfaced (name it in the task prose): the
**silent** ack is `cmd-sheet-del` on the blank fixture — one sheet in the
workbook, click Delete sheet, the app answers neither ok nor refusal but
`"paint page 2 failed — no sheet 2 (the workbook holds 1)"` (artifact
`liveTabs`[].controls[], ackKind `silent`). `gate/register.json` pins
`Sheets:cmd-sheet-del` as EXPECTED state-empty refusal (HONEST list) — the
census proves the current answer is silent, not honest. The last-sheet delete
must answer its honest state-empty refusal (and stay off the HONEST list the
moment it ever answers ok — the register's own rule).

Acts side (already measured, do not regress): the sheet effect cohort is
**82/82 PROVED, 0 gap** (`apps/web/apps/sheet-leptos/gate/effect-results.json`
`counts: {controls: 82, proved: 82, gap: 0}` — window.woSetup arms the state,
the real bus drives the control, window.woProbe reads the engine back, probe.rs
is the woProbe shape; the six chart inserts are real session-held wo-chart
models with the xlsx drawing leg DECLARED deferred). The census acks tell the
ribbon half: 51 ok / 23 refused / 1 silent. The refusal leg is mostly honest
(docserver-file verbs refuse with named reasons on a local boot); the missing
half is presence + placement.

Conformance side (not regressed): the L4-NONDOCX-CONFORMANCE pair
`census/ledger/sheet-l4-conformance.json` scores 34/34 paired fields present,
32 driving observable state (WO tabs File,Home,Data,Sheets,View,Edit; the
React Formula tab `missingInWo` — this campaign's formula tab CLOSES that
divider's spirit at ribbon level).

The ledger ladder for the four `<app>.ribbon.leptos` rows is
`census/ledger/build.py:1781-1812`: **L4 = full presence + full ok-acks + zero
missing AND zero extras** (the ceiling; pdf.ribbon.leptos reached the ladder's
honest level in X7 — the fresh ledger records the walk), presence AND ok-acks
both ≥ 50% → L2, measured-but-thin → L1. build.py decides the level
mechanically from the fresh artifacts — no hand-tiering. The effect-probe
re-score (build.py's `effect-probe.py --check` gate) fails the build on a
stale vendor — every scorer invocation pins
`WO_SERVER_REPO=/home/weiss/git/World-Office/server` (the legacy default is
server-leptos-port, NEVER ours).

## Campaign shape (proven: WIRE → ACTS → PROBE → LEDGER)

Four serial tasks (one worker, glm-flash — ribbon plumbing + probe wiring, not
new subsystems; the wo-app-pdf family's record, run one campaign earlier on
the same shape). The two WIRE legs share `ops.rs` + the gate dir, so they run
SERIALLY (the branch-base staleness lesson); PROBE → LEDGER strictly serial
(PROBE writes the register the LEDGER consumes).

### X8-RIBBON (server, WIRE, glm-flash)

Render the app's OWN spec: all five censused spec tabs (home/insert/layout/
formula/datatable — cloud stays excluded, WOPI-gated, the artifact's declared
divergence) carrying all 78 controls at the spec tab/group/id/command, the
insert + layout tabs behind the spec's own `ctx.isEditMode` switch — the sheet
app gains the pdf precedent's `AppCtx.edit_mode` flag (pdf ops.rs:189
`pub edit_mode: RwSignal<bool>` is the pattern) so a local editing boot mounts
them (the census's own rule: a ctx-dependent predicate stays SCORED — the live
app IS an editing session); the datatable tab obeys its spec's own
`() => false` and stays unrendered. Every dispatch either real (the six
formula controls that map to real planes, format-painter, cell-styles,
format-cells, headings, and every re-homed control) or an HONEST refusal that
names the unwired plane — never silent, never fake. Fix the 33 placements by
re-homing cmd-* to their spec tabs, resolve the shared func-sum (ship
`cmd-func-sum` at its spec home), reconcile the 34 extraLive (map onto a spec
command or remove; any survivor is a named declared divergence in the gate
output), and make `cmd-sheet-del`'s last-sheet answer the honest state-empty
refusal (silent 1 → 0). `bar_tabs()` grows to the spec set and
`bus_and_bar_agree_exactly` grows with it (CommandBus::audit stays clean).
The spec source of truth for the worker: `wo-test-harness
census/ledger/specs/spreadsheet-ribbon.ts` (vendored, sha256-pinned) + the
React behavior reference `/home/weiss/git/wo-server-fleet/apps/web/apps/
spreadsheeteditor-react` (read-only).

GATE (house style, `apps/web/apps/sheet-leptos/gate/sheet-ribbon.cjs` — READ
`gate/smoke.cjs` + `gate/sweep.cjs` + pdf's `gate/pdf-ribbon.cjs` first):
trunk build (the smoke.sh idiom), private-port serve, boot
`?doc=sample.xlsx`, walk the five spec tabs, assert every spec control
present at its tab/group with the spec id, drive every button (status-line
ack kind ok or refusal — never undefined), print `RIBBON-OK <tab>` per scored
tab and a final `RIBBON-PRESENT 67/67` line.
NODE_PATH=/tmp/wo-pw/node_modules,
PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright. Zero page errors.

Floor: **67/67** spec visible controls present (49 base → 67), placement
findings **0** (base 33), silent acks **0** (base 1), page errors 0.

### X8-ACTS (server, WIRE, glm-flash, after X8-RIBBON)

Grow the effect cohort to the full post-reshape command set:
`gate/effect.sh` + `gate/effects.cjs` arm each command's state via
`window.woSetup`, drive the REAL bus (click/selectOption), read the engine
back via `window.woProbe`; verdict `proved` or honest `gap` (the refusal
named), 0 verdict-less rows, 0 silent, re-bake `gate/effect-results.json`
(sorted keys, static strings, no timestamps — a re-run must not churn the
file). The 82 proved controls stay proved (do not re-tier a proved control);
the new/re-homed commands join the cohort. Then the vendored scorer must be
fresh against the SERVER repo (not the legacy server-leptos-port default):
`WO_SERVER_REPO=/home/weiss/git/World-Office/server /usr/bin/python3
census/ledger/effect-probe.py --check` → exit 0.

Floor: the cohort covers every command-bar command (≥ **100** rows — 82
measured base + the 18 missing spec controls at minimum), proved + gap ==
controls, gaps ≤ **12** (from measurement: the old 82-command cohort proved
82/82 with 0 gaps; the hard-unwired planes are online-pictures, insert-icons,
insert-header, insert-footer, trace-precedents, trace-dependents — 6 named
candidates — plus headroom for what the WIRE leg proves genuinely stuck), 0
verdict-less rows.

### X8-PROBE (harness, PROBE, glm-flash, after X8-ACTS)

Re-run `census/ledger/sheet-ribbon-leptos.test.mjs` against a dist built from
the MERGED server main (flock /tmp/wo-trunk.lock; `trunk build --release` in
`apps/web/apps/sheet-leptos` per gate/smoke.sh; dist mtime > server HEAD;
`WO_SHEET_DIST=/home/weiss/git/World-Office/server/apps/web/apps/sheet-leptos/dist`
— the probe's default points at the legacy server-leptos-port tree, NEVER
ours). Regenerate `census/ledger/sheet-ribbon-leptos.json` from the fresh
walk — same generator discipline as the original CM-SHEET-PRES artifact (no
hand-copied numbers). Re-vendor `census/ledger/effect-probe-results.json`
with `WO_SERVER_REPO=/home/weiss/git/World-Office/server`.

Floors (from the measured base, not inherited): summary.specVisible **67**,
present **67** (the WIRE floor, confirmed on the merged dist), silent **0**
(base 1), placement **0** (base 33), clicked ≥ **60**, ackedOk ≥ **45** (half
of the ≥90 buttons the reshaped bar carries; base was 51/75), every refusal
carries its named reason in the artifact, the vendored spec sha256 unchanged
(the census measured the SAME spec, never a loosened one). The arithmetic
stretch is the L4 ladder (full ok-acks + zero missing + zero extraLive) —
if the wired planes answer ok and the docserver/unwired-plane legs are the
only refusals, the row lands at the ceiling; if not, that is a finding, not a
failure to hide. HONESTY RULE: never loosen the probe, never re-tier by hand.

### X8-LEDGER (harness, LEDGER, glm-flash, after X8-PROBE)

Land the outcome: `census/ledger/build.py` merges the fresh
sheet-ribbon-leptos.json through the ribbon ladder (:1781-1812) and re-scores
`sheet.ribbon.leptos` via the effect-probe merge (L4 if the ladder is fully
green, else the ladder's honest level — build.py decides, mechanically).
Then the standing checks: `census/ledger/coverage-check.py`,
`test-no-parked.py`, `stale-evidence.check.py`, and a `knowledge/GATES.md`
note naming wo-app-sheet with the fresh numbers.

Floors: ledger builds green; row count stays **544**; L0 stays **0**; L1
stays **0**; totals == scan; `sheet.ribbon.leptos` level ≥ 2 with fresh
(≥40-char) evidence quoting the fresh present/67; effect-probe --check fresh
against the server repo; GATES.md names the campaign. HONESTY RULE: do not
promote past what the fresh walk proves; do not park anything.

## Sequencing and conflict discipline

- X8-RIBBON → X8-ACTS → X8-PROBE → X8-LEDGER, strictly serial (deps chain):
  RIBBON and ACTS share `apps/web/apps/sheet-leptos/src/ops.rs` and the gate
  dir; the roadmap's per-app WIRE parallelism does NOT apply inside one app.
- The shared dist serializes builds with `flock /tmp/wo-trunk.lock`; the
  PROBE verifies dist mtime > server HEAD or rebuilds.
- Ledger-writing serialization rule: no other ledger-writing campaign may run
  concurrently (X9 presentation is sequenced after X8 anyway).
- Workers never push — af merges; the plan doc lands via af merge; mirrors
  sync after (scripts/push-mirrors.sh).

## Known traps to carry into the task prose

- NO braces in accept strings — af mangles them into syntax errors (the r1
  SI-DOCS lesson); brace-heavy python goes into campaign gates/*.py called
  by absolute path.
- Gates judge MECHANICALLY: file existence, grep-able output markers, test
  greps; floors state numbers derived from measurement.
- A green gate never hides a gap: honest refusals are the expected shape for
  unwired planes; a silent stub that greens the census is a defect (the
  cmd-sheet-del lesson — the register said HONEST, the census measured
  SILENT).
- The census scores the ctx-gated tabs (insert/layout) — the edit-mode
  context must actually mount them in a local editing boot, or presence
  stalls at 49/67. The spec's gate is the app's own contract: add the flag,
  never delete the predicate.
- The datatable tab stays OUT of the floor (the spec's own
  `visible: () => false` — the census's declared divergence), exactly like
  pdf's cloud tab.
- `effect-probe.py` and `ribbon-app-probes.cjs` default to server-leptos-port;
  the campaign rule is wo-server = /home/weiss/git/World-Office/server — every
  probe/scorer invocation pins WO_SERVER_REPO / WO_SHEET_DIST to the server
  repo's sheet dist.
- The ALIAS table (currency-format→currency, percent-format→percent,
  decimal-format→decimal-plus, conditional-formatting→cond-format, size→
  page-size, func-sum→sum) is the OLD bar's rename list; the X7 precedent is
  to ship the spec ids VERBATIM (cmd-<spec-id>) so the id-first join pairs
  them — retire aliases only when the live id really is the old one, and say
  so in the gate output.
- Worktree gate discipline: trunk build under flock; a worker's accept runs
  the DOM gate against ITS OWN committed dist, the PROBE re-walks on MERGED
  main.
- /usr/bin/python3 only; `cargo test -p` does not resolve for the leptos
  apps — cd into the crate (the GATES.md truth).

## Out of scope (named, deferred)

- The cloud tab stays out of the census contract (WOPI-gated; the artifact's
  declared divergence — visible = ctx.isWopi, a local dist boot is not a WOPI
  session).
- The datatable contextual tab stays unrendered (the spec's own
  `visible: () => false`, "toggle via context when ready" — table-selection
  context is not built; the census scores it 0 by declared divergence).
- Real insert-object data models (picture bytes/shape drawing/table model/
  icon library/online-pictures service) and header/footer page chrome: this
  campaign requires their CONTROLS + honest acks, not their data models.
- Formula-audit arrow rendering (trace-precedents/trace-dependents
  visualization) and a real defined-names manager UI: honest refusals until
  those planes are real; the calculation automatic/manual toggles should map
  to the engine's real calc behavior if it exists — probe, don't assume.
- The other two unfixed apps (presentation 18%, visio 58.3%) are X9/X10, same
  shape.
- X11 wo-complete-gate is the final audit (harness-only, 2 tasks) — not here.

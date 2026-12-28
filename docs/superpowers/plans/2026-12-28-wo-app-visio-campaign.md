# wo-app-visio (X10) — drive the visio ribbon to spec parity, then census → acts → ledger

Written 2026-12-28 on main @ abe44cf49 (harness main @ 508c297). Seeded by the
measured ribbon census in `wo-test-harness/census/ledger/visio-ribbon-leptos.json`
(the CM-PDF-VISIO artifact): the visio-leptos live bar keeps **7/12** of its own
editor-common ribbon spec — **58.3% presence**, exactly the number the roadmap
quotes for X10 — with a small, fully-named fix surface: **5** spec controls with
no live pairing, **1** placement finding (export-svg lives on the live `file`
tab, the spec places it on `view`), **23** extra-live controls the deliberately
minimal spec does not name, and **0** silent acks. This is X10 of the completion
roadmap (2026-12-24-completion-roadmap.md §X7–X10, the fleet block): *"X8
wo-app-sheet, X9 wo-app-presentation, X10 wo-app-visio (visio 58.3%): same
shape, per-app censuses already reconcile at L2 — the campaigns drive them to
the word standard."*

## The measured base (floors derive from this, never inherited)

Every number below is read out of `census/ledger/visio-ribbon-leptos.json`
(`summary` + `findings[]` + `perTab[]` + `controls[]` + `liveTabs[]`), the
vendored spec `census/ledger/specs/visio-ribbon.ts` (157 lines, sha256
ff1e6fe0620dec44b94750ed484c4da12c32f0cde6e6d467e6c35df6be966f35 pinned in the
artifact, sourced from editor-common @ 527aca46), the ledger row
`census/ledger/ledger.json` feature `visio.ribbon.leptos` (level 2, cluster
nondocx, kind conformance), the visio effect cohort
`apps/web/apps/visio-leptos/gate/effect-results.json`, and the parity register
`apps/web/apps/visio-leptos/gate/register.json`.

Census `summary`: specControls **12**, specVisible **12**, specContextual
**0**, specGatedTabs `[]`, present **7**, absent **5**, shared **0**,
placement **1**, presentPct **58.3**, liveControls **30**, extraLive **23**,
clicked **29**, ackedOk **22**, refused **7**, silent **0**, ackOkPct **75.9**,
missingSpecTabs `[]`.

Per-tab (spec → live): view **7/12** — the only tab the spec names. The spec's
own header says why it is small: *"Currently minimal — View tab only
(Monaco-based code editor with flowchart overlay). Future: Home/Design tabs
when native Visio rendering is ready."* The live app's full file/home/view/edit
bar (4 tabs / 30 controls, `apps/web/apps/visio-leptos/src/ops.rs:1286
bar_tabs()`, with `ops.rs:1440` asserting `dispatched.len() == 30`) is measured
in the reverse direction (extraLive[]) so the spec's smallness stays visible —
the census probe module `ribbon-app-probes.cjs` documents this contract in its
visio entry: the app needs NO alias (fit-page/fit-width match by id,
export-svg/interface-theme/toggle-minimap by live dispatch, zoom-level /
snap-to-grid by label). The cloud tab is excluded from the census contract
entirely (WOPI-gated: `visible = ctx.isWopi`; a local dist boot is not a WOPI
session — the spec note's declared divergence, exactly pdf's).

The 5 missing controls, exact tab/group/id/command/type (the fix surface):

| spec tab/group | id | type | command | the measured state |
|---|---|---|---|---|
| view/editor-mode | toggle-editor-mode | button | toggleEditorMode | deliberately not in the live bar — ops.rs:1346: the React app's editor mode *"reveals the flowchart editor surface this port doesn't ship"* |
| view/view-code | toggle-word-wrap | button | toggleWordWrap | deliberately not in the live bar — ops.rs:1346: *"wordWrap is a dead store-only toggle (never read, Monaco not mounted)"*; the React store carries it (VisioStore.ts:217 `wordWrap = true`, :309 `setWordWrap`) |
| view/view-show | show-toolbar | checkbox | — (label "Always show toolbar", checked () => true) | no live pairing |
| view/view-show | show-statusbar | checkbox | — (label "Status Bar") | no live pairing |
| view/view-show | show-left-panel | checkbox | — (label "Left Panel") | no live pairing |

Plus the reconcile surface: **1 placement** finding (spec view/export-svg is
implemented by `cmd-export-svg` but on live tab `file` — re-home it to `view`),
and **23 extraLive** (file-tab extras cmd-new/cmd-save/cmd-export-png, the
home-tab shape family — 4 inserts, duplicate/move/delete/connect/select-all/
clear-selection/undo/redo — the view-tab zoom-in/zoom-out, and the edit-tab
cut/copy/paste/find/replace/format). HONESTY NOTE on the extras: unlike sheet
(where the spec names the whole bar), the visio spec is deliberately view-only;
the 23 extras are the app's real, effect-proved commands. Removing proved
controls to green a census is metric-gaming — they stay, honestly reported, the
pdf precedent (X7 landed 57/57 presence with 12 extraLive findings standing).
That puts the ladder's L4 ceiling (zero extras) out of reach BY THE SPEC'S OWN
MINIMALITY; the honest level for this row is L2 (presence + ok-acks both ≥
50% — where it already sits) until a future spec revision grows the contract.

Acts side (already measured, do not regress): the visio effect cohort is
**30 controls, 28 proved, 2 gap** (`apps/web/apps/visio-leptos/gate/
effect-results.json` counts — window.woSetup arms the state, the real bus
drives the control, window.woProbe reads the engine back). The 2 gaps are the
docserver conversion round-trips cmd-export-svg / cmd-export-png: with
WO_DOCSERVER_URL set the probe quotes the LIVE docserver's own answer
(`/api/conversion/formats` has no vsdx→svg or vsdx→png pair — E-SLIDE-VISIO
re-measured live; the only vsdx targets the matrix has are identity flips and a
JSON bridge dump, and no diagram render pipeline exists to build one).
cmd-save is PROVED through the live docserver save/reload round-trip. The
census acks tell the ribbon half: 22 ok / 7 refused / 0 silent; every refusal
names its reason (newDocument/saveDocument/exportSvg/exportPng answer the
docserver/conversion legs on a local boot; connect demands exactly 2 selected
shapes; find names the missing text-find host; format names the missing
document-wide format op). `gate/register.json` is the empty baseline
("All gaps are measured live by gate/sweep.cjs; nothing pinned yet") — no
HONEST-list pins to reconcile, no silent-ack defect to fix.

## Campaign shape (proven: WIRE → ACTS → PROBE → LEDGER)

Four serial tasks (one worker, glm-flash — ribbon plumbing + probe wiring, not
new subsystems; the wo-app-pdf/wo-app-sheet family's record on the same shape).
All four share `ops.rs` (WIRE+ACTS) or serialize on the shared dist, and PROBE
→ LEDGER strictly serial (PROBE writes the artifact the LEDGER consumes), so
the deps chain is total: X10-RIBBON → X10-ACTS → X10-PROBE → X10-LEDGER.

### X10-RIBBON (server, WIRE, glm-flash)

Close the presence gap: render ALL 12 spec controls at their spec
tab/group/id/command on the live `view` tab, the spec ids VERBATIM as
`cmd-<spec-id>` (the X7 precedent — the probe's id-first join then pairs them
with no alias table). Concretely: re-home `cmd-export-svg` from the file tab to
`view` (placement 1 → 0); add `cmd-toggle-editor-mode` (view/editor-mode), 
`cmd-toggle-word-wrap` (view/view-code), and the three `view-show` checkboxes
`cmd-show-toolbar`, `cmd-show-statusbar`, `cmd-show-left-panel` (view/view-show).
Every dispatch is real or honestly refused: show-toolbar/show-statusbar toggle
real chrome the frame already ships (the command bar and the status line,
lib.rs:135) through the layout store the way cmd-minimap/cmd-theme already do;
toggle-word-wrap flips the wordWrap store flag the React reference also
carries, acking plainly that the Monaco surface is not mounted (parity with the
React app's own store-only toggle — never pretend a code editor appeared);
toggle-editor-mode answers the honest refusal naming the unshipped flowchart
code-editor surface (ops.rs:1346 is the measured reason); show-left-panel
honestly reports whether any panel surface exists to show. The three show-*
checkboxes may also flip real layout flags with the panel absent — the effect
probe (X10-ACTS) then asserts exactly what IS true. Never silent, never fake.
`bar_tabs()` grows 30 → 35 and `bus_and_bar_agree_exactly` grows with it
(`ops.rs:1440`'s assertion updated to the new count; CommandBus::audit stays
clean). The 23 extraLive controls stay put — they are the app's proved bar; the
gate reports each as a named divergence, the pdf precedent.

The spec source of truth for the worker: `wo-test-harness
census/ledger/specs/visio-ribbon.ts` (vendored, sha256-pinned — NEVER edit it)
+ the React behavior reference `/home/weiss/git/wo-server-fleet/apps/web/apps/
visioeditor-react` (read-only: Toolbar/ViewTab.tsx, stores/VisioStore.ts).

GATE (house style, `apps/web/apps/visio-leptos/gate/visio-ribbon.cjs` — READ
`gate/smoke.cjs` + `gate/sweep.cjs` + pdf's `gate/pdf-ribbon.cjs` first): trunk
build (the smoke.sh idiom), private-port serve, boot `?doc=sample.vsdx`, walk
the spec's view tab groups, assert every spec control present at its
tab/group with the spec id, drive every button and checkbox (status-line ack
kind ok or refusal — never undefined), print `VISIO-RIBBON-OK <group>` per
scored group and a final `VISIO-RIBBON-PRESENT 12/12` line. 
NODE_PATH=/tmp/wo-pw/node_modules,
PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright. Zero page errors.

Floor: **12/12** spec visible controls present (7 base → 12), placement
findings **0** (base 1), silent acks **0** (base 0 — do not regress), page
errors 0.

### X10-ACTS (server, WIRE, glm-flash, after X10-RIBBON)

Grow the effect cohort to the full post-reshape command set:
`gate/effect.sh` + `gate/effects.cjs` arm each command's state via
`window.woSetup`, drive the REAL bus (click/selectOption), read the engine back
via `window.woProbe`; verdict `proved` or honest `gap` (the refusal named), 0
verdict-less rows, 0 silent, re-bake `gate/effect-results.json` (sorted keys,
static strings, no timestamps — a re-run must not churn the file). The 30
proved-or-honestly-gapped controls keep their verdicts (do not re-tier); the
5 new commands join the cohort. The docserver-backed legs keep the cohort's
PREFLIGHT rule (set-but-unreachable WO_DOCSERVER_URL FAILS loudly, never a
silent skip). Then the vendored scorer must be fresh against the SERVER repo
(not the legacy server-leptos-port default): `WO_SERVER_REPO=/home/weiss/git/
World-Office/server /usr/bin/python3 census/ledger/effect-probe.py --check` →
exit 0 (effect-probe.py:56 already maps visio → the
`visio.ribbon.leptos` row + the visio effect-results file).

Floor: the cohort covers every command-bar command (≥ **35** rows — 30
measured base + the 5 new spec controls at minimum), proved + gap ==
controls, gaps ≤ **4** (from measurement: base 2 named — export-svg/export-png
docserver UnsupportedFormat — plus at most 2 of the new controls proving
genuinely stuck, editor-mode and left-panel the named candidates), 0
verdict-less rows.

### X10-PROBE (harness, PROBE, glm-flash, after X10-ACTS)

Re-run `census/ledger/visio-ribbon-leptos.test.mjs` against a dist built from
the MERGED server main (flock /tmp/wo-trunk.lock; `trunk build --release` in
`apps/web/apps/visio-leptos` per gate/smoke.sh; dist mtime > server HEAD;
`WO_VISIO_DIST=/home/weiss/git/World-Office/server/apps/web/apps/visio-leptos/dist`
— the probe's default points at the legacy server-leptos-port tree, NEVER
ours; ribbon-app-probes.cjs:90). Regenerate
`census/ledger/visio-ribbon-leptos.json` from the fresh walk — same generator
discipline as the original CM-PDF-VISIO artifact (no hand-copied numbers).
Re-vendor `census/ledger/effect-probe-results.json` with
`WO_SERVER_REPO=/home/weiss/git/World-Office/server`.

Floors (from the measured base, not inherited): summary.specVisible **12**,
present **12** (the WIRE floor, confirmed on the merged dist), absent **0**,
placement **0** (base 1), silent **0** (base 0), clicked ≥ **31** (29 base +
the 2 new buttons at minimum), ackedOk ≥ **22** (the base must not regress),
every refusal carries its named reason in the artifact, the vendored spec
sha256 unchanged (ff1e6fe0620dec44b94750ed484c4da12c32f0cde6e6d467e6c35df6be966f35
— the census measured the SAME spec, never a loosened one). extraLive honestly
re-counted (the bar grew; the census's reverse direction reports it — the
pdf precedent keeps extras standing). The arithmetic stretch is the L4 ladder
(full ok-acks + zero missing + zero placement + zero extraLive) — with 23+
extras standing it is honestly out of reach this campaign; if the wired
controls answer ok and the docserver/unshipped-surface legs are the only
refusals, the row lands at its ladder's honest level. HONESTY RULE: never
loosen the probe, never re-tier by hand, never edit the vendored spec.

### X10-LEDGER (harness, LEDGER, glm-flash, after X10-PROBE)

Land the outcome: `census/ledger/build.py` merges the fresh
visio-ribbon-leptos.json through the ribbon ladder (`build.py:1781-1812`:
L4 = full presence + full ok-acks + zero missing AND zero extras; presence AND
ok-acks both ≥ 50% → L2; else L1 — build.py decides the level mechanically
from the fresh artifacts, no hand-tiering) and re-scores `visio.ribbon.leptos`
via the effect-probe merge (build.py:56 maps the row). Then the standing
checks: `census/ledger/coverage-check.py`, `test-no-parked.py`,
`stale-evidence.check.py`, and a `knowledge/GATES.md` note naming wo-app-visio
with the fresh numbers.

Floors: ledger builds green; row count stays **544**; L0 stays **0**; L1 stays
**0**; totals == scan; `visio.ribbon.leptos` level ≥ 2 with fresh (≥40-char)
evidence quoting the fresh present/12; `pdf.ribbon.leptos` stays landed (≥ L2,
the X7 outcome); effect-probe --check fresh against the server repo; GATES.md
names the campaign. HONESTY RULE: do not promote past what the fresh walk
proves; do not park anything.

## Sequencing and conflict discipline

- X10-RIBBON → X10-ACTS → X10-PROBE → X10-LEDGER, strictly serial (deps
  chain): RIBBON and ACTS share `apps/web/apps/visio-leptos/src/ops.rs` and
  the gate dir; the roadmap's per-app WIRE parallelism does NOT apply inside
  one app.
- The shared dist serializes builds with `flock /tmp/wo-trunk.lock`; the
  PROBE verifies dist mtime > server HEAD or rebuilds.
- Ledger-writing serialization rule: no other ledger-writing campaign may run
  concurrently (X8 sheet / X9 presentation are the same resource; the
  roadmap sequences the fleet block serially for ledger legs).
- Workers never push — af merges; the plan doc lands via af merge; mirrors
  sync after (scripts/push-mirrors.sh).

## Known traps to carry into the task prose

- NO braces in accept strings — af mangles them into syntax errors (the r1
  SI-DOCS lesson); brace-heavy python goes into campaign gates/*.py called by
  absolute path.
- Gates judge MECHANICALLY: file existence, grep-able output markers, test
  greps; floors state numbers derived from measurement.
- A green gate never hides a gap: honest refusals are the expected shape for
  unwired planes (the docserver conversion legs, the unshipped editor-mode
  surface); a silent stub that greens the census is a defect. The current bar
  has ZERO silent acks — keep it that way.
- The spec's smallness is a FEATURE of the measurement contract: 23 extraLive
  findings stay standing (pdf landed 12). Removing proved controls to green
  the census is metric-gaming; the honest level for this row is L2 until the
  vendored spec itself grows (and the spec is pinned — NEVER edit it).
- ops.rs:1346 documents WHY toggle-editor-mode/toggle-word-wrap were
  deliberately absent — the WIRE leg replaces that comment with real controls
  whose acks state the same truth plainly (store-only toggle / unshipped
  surface), it does not delete the knowledge.
- `effect-probe.py` and `ribbon-app-probes.cjs` default to server-leptos-port;
  the campaign rule is wo-server = /home/weiss/git/World-Office/server — every
  probe/scorer invocation pins WO_SERVER_REPO / WO_VISIO_DIST to the server
  repo's visio dist.
- The census's own contract (visio-ribbon-leptos.test.mjs asserts before
  exit): specVisible ≥ 10, present ≥ 1, clicked ≥ 15, ackedOk ≥ 1, perTab[]
  and findings[] non-empty — the fresh walk clears all of these with room to
  spare.
- Worktree gate discipline: trunk build under flock; a worker's accept runs
  the DOM gate against ITS OWN committed dist, the PROBE re-walks on MERGED
  main.
- /usr/bin/python3 only; `cargo test -p` does not resolve for the leptos
  apps — cd into the crate (the GATES.md truth).
- The fixture the census boots (?doc=sample.vsdx) is
  `apps/web/apps/visio-leptos/tests/fixture/sample.vsdx` — gate/smoke.sh
  copies it next to the bundle; do the same before any probe run.

## Out of scope (named, deferred)

- The docserver conversion legs stay deferred: vsdx→svg/png is the LIVE
  docserver's measured UnsupportedFormat answer (`/api/conversion/formats` has
  no such pair; E-SLIDE-VISIO re-measured live) — a real conversion needs a
  diagram render pipeline that does not exist; cmd-export-svg/png keep their
  honest named gaps.
- The Monaco flowchart code-editor surface (editor mode) is not shipped in
  this port — cmd-toggle-editor-mode renders and answers honestly; BUILDING
  the surface is a product decision, not this campaign.
- The cloud tab stays out of the census contract (WOPI-gated; the spec note's
  declared divergence — visible = ctx.isWopi; a local dist boot is not a WOPI
  session).
- Home/Design spec tabs: the vendored spec's own header defers them ("Future:
  Home/Design tabs when native Visio rendering is ready") — growing the spec
  is upstream's move; this campaign renders the spec AS PINNED.
- The 23 extraLive controls are NOT deleted or re-homed to invented spec rows
  — the spec names no home/edit/file tabs; they stand as the census's
  reverse-direction findings.

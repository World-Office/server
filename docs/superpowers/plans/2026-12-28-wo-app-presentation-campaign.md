# wo-app-presentation (X9) — drive the presentation ribbon to spec parity, then census → acts → ledger

Written 2026-12-28 on server main @ 5eed62876 (harness main @ 6035c5e). Seeded by
the measured ribbon census in `wo-test-harness/census/ledger/presentation-ribbon-leptos.json`
(the CM-SHEET-PRES artifact, commit 807b9ad 2026-12-08): the presentation-leptos
live bar keeps **20/111** of its own editor-common ribbon spec — **18% presence**,
now the LOWEST of the four-app fleet now that X7 drove pdf to 57/57 (100%) and X8
drove sheet to 67/67 (100%) — with **91** spec controls missing (the entire
transitions and animation tabs among them), **5** placement findings, **15**
extra-live controls, **2** shared pairings, and 0 silent acks. This is X9 of the
completion roadmap (2026-12-24-completion-roadmap.md §X7–X10, the fleet block):
*"X8 wo-app-sheet, X9 wo-app-presentation, X10 wo-app-visio (visio 58.3%): same
shape, per-app censuses already reconcile at L2 — the campaigns drive them to
the word standard."*

## The measured base (floors derive from this, never inherited)

Every number below is read out of `census/ledger/presentation-ribbon-leptos.json`
(`summary` + `findings[]` + `perTab[]` + `controls[]` + `liveTabs[]`), the vendored
spec `census/ledger/specs/presentation-ribbon.ts` (1146 lines, sha256
91bb1e3b0c8eeb0608447447ae23c9311cdb6dbeb20afac776b50d2216133d66, sourced from
editor-common @ c9855777 per `census/ledger/ribbon-app-probes.cjs:98`), the ledger
row `census/ledger/ledger.json` feature `presentation.ribbon.leptos` (level 2,
cluster nondocx, 4 evidence rows), the presentation effect cohort
`apps/web/apps/presentation-leptos/gate/effect-results.json` (server repo), and
the parity register `apps/web/apps/presentation-leptos/gate/register.json`
(empty baseline — "all gaps are measured live by gate/sweep.cjs").

Census `summary`: specControls **115**, specVisible **111**, specContextual
**4**, present **20**, absent **91**, shared **2**, placement **5**,
presentPct **18**, liveControls **33**, extraLive **15**, clicked **32**,
ackedOk **27**, refused **5**, silent **0**, ackOkPct **84.4**,
missingSpecTabs `["animation"]`, specGatedTabs `["insert", "design"]`.

Per-tab (spec visible → present): home **9/40**, insert **5/22** (the spec tab
is `visible: (ctx) => ctx.isEditMode`, spec presentation-ribbon.ts:407 — the
live insert tab happens to exist but carries only 4 controls), design **5/13**
(same gate, spec :619 — the live design tab carries 6), transitions **1/22**
(spec :746, ungated — NO live transitions tab; the one present row is
effect-fade, placed on the live design tab), animation **0/14** (spec :952,
ungated — NO live animation tab at all; the tab's 4 contextual controls —
anim-preview-play/stop, move-earlier, move-later — are `visible: () => false`,
spec :999/:1122, scored 0 by the census's declared divergence, exactly sheet's
datatable tab and pdf's WOPI-gated cloud tab). The live bar: file 4 + home 14 +
insert 4 + design 6 + view 5 = **33** controls (the census gate check "5 tabs /
33 controls").

The 91 missing controls, by bucket (the exact register is the artifact's
`findings[]` of kind `missing-control`; per-tab absent: home 31, insert 17,
design 8, transitions 21, animation 14):

| tab | missing | fix surface |
|---|---|---|
| home (31) | clipboard cut/copy/paste/format-painter; font bold/italic/underline/strikethrough/font-size-increase/font-size-decrease + text-color/highlight (color-pickers); paragraph bullets/numbering, align left/center/right/top/middle/bottom, distribute-h/v, indent-decrease/increase, line-spacing, text-direction (14); drawing quick-styles; slideshow start-slideshow; editing find/replace; zoom fit-to-width | the deck text model carries bold/italic (`core/crates/wo-slide/src/model.rs:769-770`) and the theme plane exists (`model.rs:27-28`) — the shape/text engines are real, probe before refusing |
| insert (17) | insert-table, connector-bent/curved, icons, 3d, picture, online-picture, photo-album, link, wordart, header-footer, date-time, slide-number, video, audio, equation, symbol | straight connector + shape + textbox + chart already proved (gate/insert-shape.cjs, insert-connector.cjs, insert-chart.cjs, insert-textbox.cjs); the external-service planes (online-pictures, icons, 3d, photo-album, video/audio) are expected honest refusals; the model planes (table, link, header-footer, date-time, slide-number, equation, symbol, wordart) are wire-or-refuse, never silent |
| design (8) | themes theme-standard/dark/gradient/modern; background bg-reset + bg-color/bg-color-start/bg-end (color-pickers) | the model carries `Presentation.theme: Option<Theme>` (model.rs:27-28) and per-slide `bg` (:130) — the theme engine has a real target |
| transitions (21) | effect none/push/wipe/split/reveal/checker/zoom/morph/circle/uncover/cover (11); duration very-fast/fast/normal/slow/very-slow (5); sound none/select (2); advance-click, advance-after (select); apply-to-all | the model carries `Slide.transition: Option<SlideTransition>` (model.rs:150) and `TransitionEffect` (:376-378) — the engine has real transition state; the app wires exactly ONE variant today (`setTransitionFade`, ops.rs:916/:930/:1569) |
| animation (14) | anim-category none/entrance/emphasis/exit/motion-path (5); anim-pane; timing onclick/with-previous/after-previous (3); duration fast/normal/slow/very-slow (4); delay (select) | the model carries `Slide.animations: Vec<AnimationData>` (model.rs:153) and `core/crates/wo-slide/src/animation.rs` exists — a real animation plane, never wired in the app |

Plus the reconcile surface: **5 placement** findings (spec home/shapes served by
cmd-insert-shape on live insert; spec home/zoom-level — a select — served by
cmd-zoom on live view; spec home/fit-to-page served by cmd-fit-slide on live
view; spec insert/insert-new-slide served by cmd-add-slide on live home; spec
transitions/effect-fade served by cmd-transition-fade on live design), **2
shared** findings (insert-new-slide and insert-shapes each pair to a live
control already claimed by their home-tab twins — both twins carry the SAME
engine command, addSlide/insertShape), and **15 extraLive** (file:
cmd-new/cmd-save/cmd-export-html/cmd-export-pptx; home: cmd-duplicate-slide/
cmd-delete-slide/cmd-move-slide-up/cmd-move-shape/cmd-delete-shape/
cmd-clear-selection/cmd-undo/cmd-redo; view: cmd-zoom-in/cmd-zoom-out/
cmd-slide-list). Note the census walked **33** live controls (2026-12-08);
`cmd-export-odp` landed in the bar later (server da6fcae7c, 2026-12-12 —
"the bar ships the React 33 commands + the ODP export the conversion matrix
reaches", ops.rs:1322) — the fresh walk sees **34**.

The ALIAS rename list for presentation (`ribbon-app-probes.cjs`
APPS.presentation.ALIAS): zoom-level→zoom, fit-to-page→fit-slide,
effect-fade→transition-fade. The X7/X8 precedent retires these: ship the spec
ids VERBATIM as `cmd-<spec-id>` (ops.rs:1167 calls the ids "the probes'
contract") so the probe's id-first join pairs them and the aliases retire.

Acts side (already measured, do not regress): the presentation effect cohort is
**34/34 PROVED, 0 gap** (`apps/web/apps/presentation-leptos/gate/effect-results.json`
`counts: {controls: 34, proved: 34, gap: 0}` — window.woSetup arms the state,
the real bus drives the control, window.woProbe reads the engine back;
`gate/effect.sh` + `gate/effects.cjs` + `gate/effect-lib.cjs`, with the
docserver PREFLIGHT rule: set-but-unreachable WO_DOCSERVER_URL fails loudly).
The census acks tell the ribbon half: 27 ok / 5 refused / 0 silent, and all
five refusals are honest, named refusals (cmd-new: docserver 404 + opened a
blank local presentation; cmd-save: no docserver document in session;
cmd-export-html: conversion 404; cmd-move-shape/cmd-delete-shape: "select a
shape first — nothing is selected").

Conformance side (not regressed): `census/ledger/slide-l4-conformance.json`
scores the paired-fields walk for the wasm presentation app — the L4-NONDOCX
pair for this app's depth probe.

The ledger ladder for the four `<app>.ribbon.leptos` rows is
`census/ledger/build.py:1781-1812`: **L4 = full presence + full ok-acks + zero
missing AND zero extraLive** (the ceiling), presence AND ok-acks both ≥ 50% →
L2, measured-but-thin → L1; build.py decides the level mechanically from the
fresh artifacts — no hand-tiering. The fleet's own measured outcomes say the
ceiling is NOT this campaign's floor: pdf landed 57/57 with **12 named**
extra-live survivors (its file-tab verbs) and sheet landed 67/67 with **32**
named — the presentation bar keeps its file-tab verbs (new/save/export-html/
export-odp/export-pptx) and its real deck verbs (duplicate/delete/move slide,
undo/redo, zoom-in/out, slide-list) the same way: named declared divergences,
each printed as its own gate line. The effect-probe re-score (build.py's
`effect-probe.py --check` gate) fails the build on a stale vendor — every
scorer invocation pins `WO_SERVER_REPO=/home/weiss/git/World-Office/server`
(the legacy default is server-leptos-port, NEVER ours).

## Campaign shape (proven: WIRE → ACTS → PROBE → LEDGER)

Four serial tasks (one worker, glm-flash — ribbon plumbing + probe wiring, not
new subsystems; the wo-app-pdf X7 and wo-app-sheet X8 family record, run on the
same shape the two campaigns before it). The two WIRE legs share `ops.rs` + the
gate dir, so they run SERIALLY (the branch-base staleness lesson); PROBE →
LEDGER strictly serial (PROBE writes the register the LEDGER consumes).

### X9-RIBBON (server, WIRE, glm-flash)

Render the app's OWN spec: all five spec tabs (home/insert/design/transitions/
animation — the 4 contextual animation controls obey their own
`visible: () => false` and stay unrendered, spec :999/:1122) carrying all 111
visible controls at the spec tab/group/id/command, the insert + design tabs
behind the spec's own `ctx.isEditMode` switch — the presentation app has NO
edit_mode today (grep: no `edit_mode` in `apps/web/apps/presentation-leptos/src/`)
and gains the pdf/sheet precedent's `AppCtx.edit_mode` flag (pdf ops.rs:189
`pub edit_mode: RwSignal<bool>`, sheet ops.rs:351 — the pattern) so a local
editing boot mounts them (the census's own rule: a ctx-dependent predicate
stays SCORED — the live app IS an editing session). Every dispatch either real
(the transition family onto `Slide.transition`, the theme family onto
`Presentation.theme`, the animation family onto `Slide.animations` — all real
model fields; the text/font/clipboard family onto the deck shape/text model;
find/replace, slideshow, fit-to-width) or an HONEST refusal naming the unwired
plane — never silent, never fake. Fix the 5 placements by re-homing cmd-* to
their spec tabs (transitions gets its own tab; the zoom select and fit-to-page
move to home/zoom), resolve the 2 shared pairings by shipping BOTH spec rows'
ids verbatim (cmd-new-slide at home/slides + cmd-insert-new-slide at
insert/insert-slides, both dispatching the real addSlide; cmd-shapes at
home/drawing + cmd-insert-shapes at insert/insert-illustrations, both
dispatching the real insertShape), reconcile the 15 extraLive (map onto a spec
command or remove; any survivor is a named declared divergence in the gate
output — the file-tab and deck verbs survive named, the pdf/sheet precedent).
The cmd ids are the probes' contract: when an id moves or renames, grep
`apps/web/apps/presentation-leptos/gate/*.cjs` for `#cmd-` and update the
driver (add-slide.cjs, delete-slide.cjs, insert-shape.cjs, … click by id) — a
gate clicking a dead id is a broken gate, not a pass. `bar_tabs()` (ops.rs:1171)
grows to the spec set and `bus_and_bar_agree_exactly_no_void_no_dead_ownership`
(ops.rs:1313, the `dispatched.len() == 34` assertion at :1322) grows with it —
CommandBus::audit stays clean (no void, no dead ownership).
The spec source of truth for the worker: `wo-test-harness
census/ledger/specs/presentation-ribbon.ts` (vendored, sha256-pinned) + the
React behavior reference `/home/weiss/git/wo-server-fleet/apps/web/apps/
presentationeditor-react` (read-only).

GATE (house style, `apps/web/apps/presentation-leptos/gate/presentation-ribbon.cjs`
— READ `gate/smoke.cjs` + `gate/sweep.cjs` FIRST, and sheet's
`gate/sheet-ribbon.cjs` + pdf's `gate/pdf-ribbon.cjs` — your X7/X8 siblings —
for the edit-mode and spec-walk idiom): trunk build (the smoke.sh idiom),
private-port serve, boot `?doc=sample.pptx` (the census's own docQuery), walk
the five spec tabs, assert every spec control present at its tab/group with the
spec id, drive every button (status-line ack kind ok or refusal — never
undefined), print `RIBBON-OK <tab>` per scored tab and a final
`RIBBON-PRESENT 111/111` line. NODE_PATH=/tmp/wo-pw/node_modules,
PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright. Zero page errors.

Floor: **111/111** spec visible controls present (20 base → 111), placement
findings **0** (base 5), silent acks **0** (base 0 — keep it there while the
bar more than triples), page errors 0.

### X9-ACTS (server, WIRE, glm-flash, after X9-RIBBON)

Grow the effect cohort to the full post-reshape command set:
`gate/effect.sh` + `gate/effects.cjs` arm each command's state via
`window.woSetup` (probe.rs:319 `setup` is the hook, probe.rs:268 `probe` the
reader), drive the REAL bus (click/selectOption), read the engine back via
`window.woProbe`; verdict `proved` or honest `gap` (the refusal named), 0
verdict-less rows, 0 silent, re-bake `gate/effect-results.json` (sorted keys,
static strings, no timestamps — a re-run must not churn the file). The 34
proved controls stay proved through the reshape (a move between tabs is not a
behavior change; do not re-tier a proved control — update their Tab:cmd-id
keys when an id moves); the 91 new spec commands join the cohort. Then the
vendored scorer must be fresh against the SERVER repo (not the legacy
server-leptos-port default): `WO_SERVER_REPO=/home/weiss/git/World-Office/server
/usr/bin/python3 census/ledger/effect-probe.py --check` → exit 0.

Floor: the cohort covers every command-bar command (≥ **125** rows — 34
measured base + the 91 missing spec controls at minimum), proved + gap ==
controls, gaps ≤ **30** (from measurement: the old 34-command cohort proved
34/34 with 0 gaps, and the census's five refusals are all honest — the
named hard-unwired candidates are the external-service planes insert-online-
picture, insert-photo-album, insert-icons, insert-3d, insert-video,
insert-audio, sound-select, and the no-local-backend planes insert-link,
insert-wordart, insert-header-footer, insert-date-time, insert-slide-number,
insert-equation, insert-symbol, start-slideshow — 15 named — plus headroom for
what the WIRE leg proves genuinely stuck), 0 verdict-less rows, every row's
effect text names its engine effect or its refusal reason.

### X9-PROBE (harness, PROBE, glm-flash, after X9-ACTS)

Re-run `census/ledger/presentation-ribbon-leptos.test.mjs` against a dist built
from the MERGED server main (flock /tmp/wo-trunk.lock; `trunk build --release`
in `apps/web/apps/presentation-leptos` per gate/smoke.sh; dist mtime > server
HEAD; `WO_PRESENTATION_DIST=/home/weiss/git/World-Office/server/apps/web/apps/
presentation-leptos/dist` — the probe's default points at the legacy
server-leptos-port tree, NEVER ours; WO_E2E_NODE_MODULES=/tmp/wo-pw/node_modules).
Regenerate `census/ledger/presentation-ribbon-leptos.json` from the fresh walk
— same generator discipline as the original CM-SHEET-PRES artifact (no
hand-copied numbers). Re-vendor `census/ledger/effect-probe-results.json` with
`WO_SERVER_REPO=/home/weiss/git/World-Office/server`.

Floors (from the measured base, not inherited): summary.specControls **115**,
specVisible **111**, present **111** (the WIRE floor, confirmed on the merged
dist), absent **0**, silent **0** (base 0), placement **0** (base 5), clicked
≥ **110**, ackedOk ≥ **55** (half of the ≥ 110 buttons the reshaped bar
carries — the build.py ladder's 50% bar; base was 27/32 = 84.4%), every
refusal carries its named reason in the artifact, the vendored spec sha256
unchanged (91bb1e3b0c8eeb0608447447ae23c9311cdb6dbeb20afac776b50d2216133d66 —
the census measured the SAME spec, never a loosened one), per-tab: every
scored spec tab fully present, missing-control findings **0** (base 91), every
extra-live finding names its live control. The L4 ceiling is named honestly:
the ladder's zero-extraLive clause is out of reach while the file-tab and deck
verbs stay (the fleet's own measured shape — pdf landed with 12 named, sheet
with 32); the honest landing is the ladder's L2 with fresh evidence, unless
the wire leg retires every extra — build.py decides, mechanically.
HONESTY RULE: never loosen the probe, never edit the vendored spec, never
re-tier verdicts by hand.

### X9-LEDGER (harness, LEDGER, glm-flash, after X9-PROBE)

Land the outcome: `census/ledger/build.py` merges the fresh
presentation-ribbon-leptos.json through the ribbon ladder (:1781-1812) and
re-scores `presentation.ribbon.leptos` via the effect-probe merge (L4 if the
ladder is fully green, else the ladder's honest level — build.py decides,
mechanically). Then the standing checks: `census/ledger/coverage-check.py`,
`census/ledger/test-no-parked.py`, `census/ledger/stale-evidence.check.py`,
and a `knowledge/GATES.md` note naming wo-app-presentation with the fresh
numbers (the X7/X8 notes are the shape).

Floors: ledger builds green; row count stays **544**; L0 stays **0**; L1 stays
**0**; totals == scan; `presentation.ribbon.leptos` level ≥ 2 with fresh
(≥40-char) evidence quoting the fresh present/111; the effect vendor fresh
against the server repo; GATES.md names the campaign. The sibling rows
pdf.ribbon.leptos / sheet.ribbon.leptos / visio.ribbon.leptos keep their
levels (the X7/X8 outcomes stay landed — do not regress them).
HONESTY RULE: do not promote past what the fresh walk proves; do not park
anything.

## Sequencing and conflict discipline

- X9-RIBBON → X9-ACTS → X9-PROBE → X9-LEDGER, strictly serial (deps chain):
  RIBBON and ACTS share `apps/web/apps/presentation-leptos/src/ops.rs` and the
  gate dir; the roadmap's per-app WIRE parallelism does NOT apply inside one
  app.
- Roadmap order X7 pdf → X8 sheet → X9 presentation → X10 visio: X8 landed its
  ribbon floor (sheet-ribbon-leptos.json now measures 67/67); X9 launches
  after X8's ledger leg closes (one ledger-writing campaign at a time —
  census/ledger/build.py is the shared serial resource).
- The shared dist serializes builds with `flock /tmp/wo-trunk.lock`; the PROBE
  verifies dist mtime > server HEAD or rebuilds.
- Workers never push — af merges; the plan doc lands via af merge; mirrors
  sync after (scripts/push-mirrors.sh).

## Known traps to carry into the task prose

- NO braces in accept strings — af mangles them into syntax errors (the r1
  SI-DOCS lesson); brace-heavy python goes into campaign gates/*.py called by
  absolute path.
- Gates judge MECHANICALLY: file existence, grep-able output markers, test
  greps; floors state numbers derived from measurement.
- A green gate never hides a gap: honest refusals are the expected shape for
  unwired planes; a silent stub is a defect (the cmd-sheet-del lesson from
  X8 — the register said HONEST, the census measured SILENT). Presentation's
  base silent is already 0 — the reshape must not introduce one.
- The census scores the ctx-gated tabs (insert/design) — the edit-mode context
  must actually mount them in a local editing boot, or presence stalls far
  below 111/111. The presentation app has NO edit_mode yet (unlike pdf/sheet
  which grew theirs in X7/X8) — the flag is part of X9-RIBBON. The spec's gate
  is the app's own contract: add the flag, never delete the predicate.
- The 4 contextual animation controls (anim-preview-play/stop, move-earlier,
  move-later) stay OUT of the floor (the spec's own `visible: () => false`,
  spec :999/:1122 — the census's declared divergence), exactly like sheet's
  datatable tab and pdf's cloud tab.
- `effect-probe.py` and `ribbon-app-probes.cjs` default to server-leptos-port;
  the campaign rule is wo-server = /home/weiss/git/World-Office/server — every
  probe/scorer invocation pins WO_SERVER_REPO / WO_PRESENTATION_DIST to the
  server repo's presentation dist.
- The ALIAS triples (zoom-level→zoom, fit-to-page→fit-slide,
  effect-fade→transition-fade) are the OLD bar's rename list; the X7/X8
  precedent is to ship the spec ids VERBATIM (cmd-<spec-id>) so the id-first
  join pairs them — retire the aliases by rendering the spec ids, not by
  editing the probe's join.
- Renaming/moving a cmd id breaks the standalone flagship gates
  (gate/add-slide.cjs, gate/delete-shape.cjs, …) and the effects.cjs cohort
  keys — grep `gate/*.cjs` for `#cmd-` when an id moves and update the driver
  in the same commit.
- The census walked 33 live controls; main's bar now ships 34
  (cmd-export-odp, da6fcae7c) — the fresh walk's clicked/liveControls numbers
  will differ from the base artifact by that growth plus the reshape; the
  floors anticipate it (clicked ≥ 110).
- Worktree gate discipline: trunk build under flock; a worker's accept runs
  the DOM gate against ITS OWN committed dist, the PROBE re-walks on MERGED
  main.
- /usr/bin/python3 only; `cargo test -p` does not resolve for the leptos apps
  — cd into the crate (the GATES.md truth).

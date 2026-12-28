# wo-app-pdf (X7) — drive the pdf ribbon to spec parity, then census → acts → ledger

Written 2026-12-28 on main @ e5a7261a3 (harness main @ 72d27aa). Seeded by the
measured ribbon census in `wo-test-harness/census/ledger/pdf-ribbon-leptos.json`
(CM-PDF-VISIO artifact): the pdf-leptos live bar keeps **9/57** of its own
editor-common ribbon spec — **15.8% presence**, the lowest of the fleet
(sheet 73.1%, visio 58.3%, presentation 18%). This is X7 of the completion
roadmap (2026-12-24-completion-roadmap.md §X7–X10, the fleet block): *"pdf at
15.8% ribbon coverage — 9/57 controls: ribbon parity first (the wo-oosurface
pattern), then census → acts → ledger."*

## The measured base (floors derive from this, never inherited)

Every number below is read out of `census/ledger/pdf-ribbon-leptos.json`
(`summary` + `findings[]` + `perTab[]`), the vendored spec
`census/ledger/specs/pdf-ribbon.ts` (684 lines, sha256 pinned in the
artifact, sourced from editor-common @ 527aca46), and the ledger row
`census/ledger/ledger.json` feature `pdf.ribbon.leptos` (level 2, cluster
nondocx, kind conformance).

Census `summary`: specControls **57**, present **9**, absent **48**, shared
**1**, placement **8**, presentPct **15.8**, liveControls **20**, extraLive
**12**, clicked **19**, ackedOk **9**, refused **10**, silent **0**,
ackOkPct **47.4**, missingSpecTabs **[insert, redact, forms]**.

Per-tab (spec → live): home **3/16**, comment **5/6**, insert **0/10**
(spec-gated:ctx), redact **0/4** (spec-gated:ctx), forms **0/11**
(spec-gated:ctx), view **1/10**. The three gated tabs are gated on
`visible: (ctx) => ctx.isEditMode` (pdf-ribbon.ts:274, :375, :436) — the
spec's own edit-mode switch is the home `toggle-edit-mode` control
(command `toggleEditMode`), so a local boot CAN reveal them; the app simply
does not render the tabs at all today.

The 48 missing controls, by bucket (the fix surface):

| bucket | rows | fix surface |
|---|---|---|
| forms/form-fields | 11 | eleven `addFormField` variants (text/combobox/dropdown/checkbox/radio/picture/email/phone/datetime/zipcode/credit) — one dispatch, eleven spec controls; nothing renders today |
| insert (4 groups) | 10 | insert-table/image/shape/chart/smartart/text/equation/textart/symbol/hyperlink — unwired planes answer HONEST refusals (house rule: a silent stub is a defect), the control itself must exist at the spec tab/group/id/command |
| home (6 groups) | 13 | clipboard cut/copy/paste (3), editing find/replace/select-all (3), navigation first/last-page (2), tools select/hand (2), zoom fit-page/fit-width (2), edit-mode toggle (1) — the search lane and page geometry already exist in the engine (`ops.rs` search/zoom/page state) |
| view (4 groups) | 9 | show-toolbar/statusbar/left-panel/right-panel (4), view-fit-page/-width (2), word-wrap/minimap (2), interface-theme (1) |
| redact (4 groups) | 4 | mark-redaction, redact-pages-btn, apply-redactions, find-redact — honest refusals until a redaction plane is real |
| comment (3 groups) | 1 | shape-comment (`annotationShapeComment`) — the text-comment/stamp/highlight/strikeout/underline tools EXIST but are placement-mismatched (see below) |

Plus the reconcile surface: **8 placement** findings (controls that exist but
live at the wrong tab/group: prev/next-page, home zoom-level, text-comment,
stamp, highlight, strikeout, underline-annotation), **1 shared** finding
(view view-zoom-level matched from two spec ids), **12 extraLive** (live bar
controls with no spec row — the file/annotate extras). The live bar is
`apps/web/apps/pdf-leptos/src/ops.rs:957 bar_tabs()` — 4 tabs / 20 commands,
with `ops.rs:1152` asserting `dispatched.len() == 20`; the shell contract is
`core/crates/wo-editor-shell/src/app_frame.rs:187 BarTab` / `:196 BarControl`
/ `:270 bar_commands`, and `CommandBus::audit` enforces bar≡bus ownership
(`ops.rs::bus_and_bar_agree_exactly`).

Acts side (already measured, do not regress): the pdf effect cohort is
**20/20 PROVED** (`apps/web/apps/pdf-leptos/gate/effect-results.json`,
re-baked green at 416128174 G-PDFSAVE and d00195bd0 G-RASTER — cmd-save and
cmd-export-png both flipped to proved), vendored fresh into
`census/ledger/effect-probe-results.json` (166 controls, 164 proved, 2 honest
refusals fleet-wide). The census acks tell the ribbon half: 9 ok / 10 refused
/ **0 silent** — the refusal leg is already honest; the missing half is
presence.

The ledger ladder for the four `<app>.ribbon.leptos` rows is
`census/ledger/build.py:1731-1746`: **L4 = full presence + full ok-acks +
zero missing/extras** (the ceiling, not reached today by any fleet app);
presence AND ok-acks both ≥ 50% → L2; measured-but-thin → L1. build.py
decides the level mechanically from the fresh artifacts — no hand-tiering.

## Campaign shape (proven: WIRE → ACTS → PROBE → LEDGER)

Four serial tasks (one worker, glm-flash — serializer/plumbing surgery, not
new subsystems; the wo-odt-serde family's record). The two WIRE legs share
`ops.rs` + the gate dir, so they run SERIALLY (the branch-base staleness
lesson); PROBE → LEDGER strictly serial (PROBE writes the register the
LEDGER consumes).

### X7-RIBBON (server, WIRE, glm-flash)

Render the app's OWN spec: all six spec tabs (home/comment/insert/redact/
forms/view; cloud stays excluded — WOPI-gated, the artifact's declared
divergence) carrying all 57 controls at the spec tab/group/id/command, the
three gated tabs behind the spec's own `ctx.isEditMode` switch, every
dispatch either real (navigation, zoom fits, edit mode, the search lane,
the annotation tools rehomed from placement to spec) or an HONEST refusal
that names the unwired plane — never silent, never fake. Fix the 8
placements, resolve the shared zoom-level, reconcile the 12 extraLive
(map onto a spec command or remove; any survivor is a named declared
divergence in the gate output). `bar_tabs()` grows to the spec set and
`bus_and_bar_agree_exactly` grows with it (CommandBus::audit stays clean).
The spec source of truth for the worker: `wo-test-harness
census/ledger/specs/pdf-ribbon.ts` (vendored, sha256-pinned) + the React
behavior reference `/home/weiss/git/wo-server-fleet/apps/web/apps/
pdfeditor-react` (read-only).

GATE (house style, `apps/web/apps/pdf-leptos/gate/pdf-ribbon.cjs` — READ
`gate/smoke.cjs` + `gate/sweep.cjs` first): trunk build (the smoke.sh
idiom), private-port serve, boot `?doc=sample.pdf`, enter edit mode (the
spec's own toggle), walk the six spec tabs, assert every spec control
present at its tab/group with the spec id, drive every button (status-line
ack kind ok or refusal — never undefined), print `RIBBON-OK <tab>` per tab
and a final `RIBBON-PRESENT 57/57` line.
NODE_PATH=/tmp/wo-pw/node_modules,
PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright. Zero page errors.

Floor: **57/57** spec controls present (9 base → 57), placement findings 0,
silent acks 0.

### X7-ACTS (server, WIRE, glm-flash, after X7-RIBBON)

Grow the effect cohort to the full command set: `gate/effect.sh` +
`gate/effects.cjs` arm each command's state via `window.woSetup`, drive the
REAL bus (click/selectOption), read the engine back via `window.woProbe`;
verdict `proved` or honest `gap` (the refusal named), 0 silent, re-bake
`gate/effect-results.json` (sorted keys, static strings, no timestamps — a
re-run must not churn the file). Then the vendored scorer must be fresh
against the SERVER repo (not the legacy server-leptos-port default):
`WO_SERVER_REPO=/home/weiss/git/World-Office/server /usr/bin/python3
census/ledger/effect-probe.py --check` → exit 0.

Floor: pdf cohort covers **every** command-bar command (≥ 50 rows),
proved + gap == controls, gaps ≤ 25 (from measurement: the old 20-command
cohort proved 20/20; the unwired insert/forms/redact planes are the honest
gap budget), 0 verdict-less rows.

### X7-PROBE (harness, PROBE, glm-flash, after X7-ACTS)

Re-run `census/ledger/pdf-ribbon-leptos.test.mjs` against a dist built from
the MERGED server main (flock /tmp/wo-trunk.lock; `trunk build --release`
in `apps/web/apps/pdf-leptos` per gate/smoke.sh; dist mtime > server HEAD;
WO_PDF_DIST pointed at it). Regenerate
`census/ledger/pdf-ribbon-leptos.json` from the fresh walk — same generator
discipline as the original CM-PDF-VISIO artifact (no hand-copied numbers).
Re-vendor `census/ledger/effect-probe-results.json` with
WO_SERVER_REPO=/home/weiss/git/World-Office/server.

Floors (from the measured base, not inherited): summary.specVisible **57**,
present **57** (the WIRE floor, confirmed on the merged dist), silent **0**,
clicked ≥ **40**, ackedOk ≥ **29** (= the build.py L2 bar of 50% of 57;
base was 9), every refusal carries its named reason in the artifact. The
arithmetic stretch is the L4 ladder (full ok-acks + zero missing/extras) —
if the wired planes answer ok and the docserver legs are the only refusals,
the row lands at the ceiling; if not, that is a finding, not a failure to
hide. HONESTY RULE: never loosen the probe, never re-tier by hand.

### X7-LEDGER (harness, LEDGER, glm-flash, after X7-PROBE)

Land the outcome: `census/ledger/build.py` merges the fresh
pdf-ribbon-leptos.json through the ribbon ladder (:1731-1746) and re-scores
`pdf.ribbon.leptos` via the effect-probe merge (L4 if the ladder is fully
green, else the ladder's honest level — build.py decides, mechanically).
Then the standing checks: `census/ledger/coverage-check.py`,
`test-no-parked.py`, `stale-evidence.check.py`, and a `knowledge/GATES.md`
note naming wo-app-pdf with the fresh numbers.

Floors: ledger builds green; row count stays **544**; L0 stays **0**; L1
stays **0**; totals == scan; `pdf.ribbon.leptos` level ≥ 2 with fresh
(≥40-char) evidence quoting the fresh present/57; effect-probe --check
fresh against the server repo; GATES.md names the campaign. HONESTY RULE:
do not promote past what the fresh walk proves; do not park anything.

## Sequencing and conflict discipline

- X7-RIBBON → X7-ACTS → X7-PROBE → X7-LEDGER, strictly serial (deps chain):
  RIBBON and ACTS share `apps/web/apps/pdf-leptos/src/ops.rs` and the gate
  dir; the roadmap's per-app WIRE parallelism does NOT apply inside one app.
- The shared dist serializes builds with `flock /tmp/wo-trunk.lock`; the
  PROBE verifies dist mtime > server HEAD or rebuilds.
- Ledger-writing serialization rule: no other ledger-writing campaign may
  run concurrently (X8 sheet is sequenced after X7 anyway).
- Workers never push — af merges; the plan doc lands via af merge; mirrors
  sync after (scripts/push-mirrors.sh).

## Known traps to carry into the task prose

- NO braces in accept strings — af mangles them into syntax errors (the r1
  SI-DOCS lesson); brace-heavy python goes into campaign gates/*.py called
  by absolute path.
- Gates judge MECHANICALLY: file existence, grep-able output markers, test
  greps; floors state numbers derived from measurement.
- A green gate never hides a gap: honest refusals are the expected shape
  for unwired planes; a silent stub that greens the census is a defect.
- The census scores the ctx-gated tabs (insert/redact/forms) — the edit-mode
  toggle must actually reveal them in the gated boot, or presence stalls at
  32/57.
- `effect-probe.py` defaults to server-leptos-port; the campaign rule is
  wo-server = /home/weiss/git/World-Office/server — every scorer invocation
  pins WO_SERVER_REPO to the server repo.
- Worktree gate discipline: trunk build under flock; a worker's accept runs
  the DOM gate against ITS OWN committed dist, the PROBE re-walks on MERGED
  main.
- /usr/bin/python3 only; `cargo test -p` does not resolve for the leptos
  apps — cd into the crate (the GATES.md truth).

## Out of scope (named, deferred)

- The cloud tab stays out of the census contract (WOPI-gated; the artifact's
  declared divergence — visible = ctx.isWopi, a local dist boot is not a
  WOPI session).
- Real redaction semantics (content removal), forms-field authoring/persist,
  insert-object planes (chart/smartart/equation/textart): this campaign
  requires their CONTROLS + honest acks, not their data models — those are
  later fleet-campaign scope (the insert/redact/forms planes, X8–X10 shape).
- The other three apps (sheet 73.1%, presentation 18%, visio 58.3%) are
  X8/X9/X10, same shape.
- X11 wo-complete-gate is the final audit (harness-only, 2 tasks) — not here.

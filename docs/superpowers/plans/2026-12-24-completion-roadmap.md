# The completion roadmap: campaigns until World-Office is complete

Written 2026-12-24 on the merged state of X-BACKCLOSE (L3 172) and mid-flight
X-ODT. This is the master sequence — every campaign between here and the
terminal condition, with measured scopes, floors, worker assignments, and the
conflict discipline that lets them run.

## What "complete" means (the measurable terminal condition)

1. **The word ledger is terminal**: 544 rows, every row carrying fresh
   evidence at its honest ceiling —
   - **L3** (acts AND survives the round-trip) for everything document-model;
   - **L2-terminal** (acts; the effect is session/UI state — quoted reason;
     the 87 session-state shortcuts and the backstage tabs live here);
   - **L4-deferred** (documented won't-ship with probe evidence — the honest
     deferral register, re-tiered from L1-with-reason);
   - **L1 = 0** (no unmeasured rows; "present but unproven" is not terminal).
   - The still-lost register (2: insert.shape, insert.smartart) is either
     closed (shape) or L4-deferred by name (smartart).
2. **The serializer is complete on BOTH lanes**: docx keep-rate 122+/122 of
   the walkable mutation set (done — X-BACKCLOSE); the ODT lane measured
   (X-ODT, running) and its gaps closed or L4-deferred by name.
3. **Dialog depth**: every dialog field-complete vs OO or L4-deferred by
   name (the 27 L4 dialog rows re-decided).
4. **The plugin surface is real**: the manager lists/installs; ≥2 working
   AI-backed plugins (translator, thesaurus) via the existing litellm
   gateway — or the whole tier honestly L4-deferred.
5. **The app fleet reaches the word standard**: sheet, presentation, pdf,
   visio each with census → acts → ledger at the same evidence bar (pdf is
   at 15.8% ribbon coverage today — the biggest gap in the fleet).
6. **The completion gate passes**: every census + gate re-run on merged HEAD
   AND on prod; GATES/INDEX regenerated; totals == scan; deploy green;
   ROADMAP.md rewritten to the closed state; v1.0.0 readiness checklist.

**The owner track is NOT an af campaign** (standing): marketing-agent creds,
traefik admin password, BrowserMCP §7, v1.0.0 publish, the `main`-not-ff PR
flow, Phase 4 desktop (deferred — cloud only).

## Ledger policy decision (recorded here, applied by the LEDGER campaigns)

L1-with-reason is not terminal. The ~96 L1 rows carrying explicit
unshipped/deferral reasons and the probe-measured noop/unshipped rows are
**re-tiered to L4** (documented gap, probe evidence kept) by the LEDGER
campaigns. L1 is reserved for genuinely unmeasured rows and drains to 0.
L2 stays only with a quoted session/UI reason (never as "not yet wired").

## The campaign sequence

Each campaign follows the proven shape: WIRE (glm-54, server code) → PROBE
(glm-flash, measurement) → LEDGER (glm-flash, promotion). Measurement-only
campaigns are PROBE+REPORT. Floors DERIVED FROM MEASUREMENT, never
inherited (the X-CTX2 lesson). Workers never push — af merges.

### X1 wo-l1-close — drain L1 to zero (harness-ledger, 3 tasks)
Measured scope: **192 L1 rows** — 14 no-evidence (references.bookmark,
plugins.×7, review.thesaurus…), ~96 with explicit deferral reasons, ~82
probe-invisible clipboard/shortcut rows (file.copy-ctrl-insert,
nonprinting-characters…).
- **X1-MEASURE** (flash, harness): fresh acts for ALL 192 — the census-acts
  pattern (act / noop / unshipped / probe-invisible with quoted evidence).
  Floor: 192/192 measured, ≥40-char evidence each, controls behave.
- **X1-WIRE** (glm-54, server): wire the commands the measurement found
  (bookmark ops exist? thesaurus via /ai/generate — grep first; only onto
  existing or new OWNED-registry ops; no fake bindings).
- **X1-LEDGER** (flash, harness): promotions (act→L2, act+persist→L3), the
  L4 re-tiering of every honest deferral (the policy above), L1 → 0.
  Floors derived from X1-MEASURE.

### X2 wo-l2-terminal — settle the 52 non-shortcut L2 rows (mixed, 3 tasks)
Measured scope: backstage tabs (file.draw/layout/references/collaboration/
protection/view/plugins — terminal-L2 UI surfaces with quoted reasons),
formatting.multilevel-list, insert.drop-cap, insert.shape, insert.smartart,
and the remaining persistence candidates.
- **X2-MEASURE** (flash): the full walk on the current build.
- **X2-WIRE** (glm-54): close what's closable (multilevel-list numbering
  definitions, drop-cap into the paragraph model — grep the ops registry
  first).
- **X2-LEDGER** (flash): persist→L3; terminal→L2 with quoted reason;
  shape/smartart route to X3/X4 outcomes.

### X3 wo-shape-persist — the shape serializer campaign (server-heavy, 3 tasks)
The last real docx gap: insert.shape acts but drops on round-trip. The
serializer carries image/chart/header parts; shapes need the
wps/drawingml shape parts written and parsed back (grep
wo-ooxml/serializer/parts — the pattern exists).
- **X3-WIRE** (glm-54): shape parts in the docx serializer + the parser
  leg; the round-trip gate extends gate/backclose-roundtrip.cjs's
  subjects. RED: today's measured lost verdict.
- **X3-PROBE/LEDGER** (flash): the shape walk + promotion.
- **smartart: L4-deferred by name** in the same LEDGER task — OO's diagram
  data model + layout engine is a product of its own; document, never fake.

### X4 wo-dialog-depth-2 — the 27 L4 dialogs (server-heavy, 2 tasks)
The dialog-depth campaign deferred 27 dialogs with documented reasons. This
campaign re-decides each: field-complete depth (the fields the OO dialog
exposes, the model effects, the persistence) or re-confirm L4 with fresh
probe evidence. glm-54 WIRE per dialog batch; flash probes.

### X5 wo-plugins-ai — the plugin surface becomes real (mixed, 3 tasks)
plugins.×7 at L1, plugin-manager at L1. The litellm gateway (glm-5.4 +
glm-5.3-flash) makes translator and thesaurus REAL (the /ai/generate path
is wired and gated); ocr via the vision model; youtube/zotero/mendeley/
speech-input L4-deferred with reasons if the embed/clip/paste surfaces
don't exist. WIRE: the plugin manager lists/loads; the two AI plugins work
end-to-end (gate: plugin act → model/insert effect → round-trip).

### X6 wo-odt-serde — close the ODT keep-rate (seeded by X-ODT-REPORT, running)
X-ODT's REPORT names the ODT serializer's gaps. This campaign closes them
to a target derived from the measured keep-rate (the docx precedent:
measured-first, then the gap register is the task list), or L4-defers the
structural remainder by name. NOT PLANNED IN DETAIL until X-ODT-REPORT
lands — the plan doc references it.

### X7–X10 wo-app-fleet — pdf, sheet, presentation, visio (the biggest block)
Each app gets the word treatment, as its own campaign:
- **X7 wo-app-pdf** (pdf at 15.8% ribbon coverage — 9/57 controls): ribbon
  parity first (the wo-oosurface pattern), then census → acts → ledger.
- **X8 wo-app-sheet**, **X9 wo-app-presentation**, **X10 wo-app-visio**
  (visio 58.3%): same shape, per-app censuses already reconcile at L2 —
  the campaigns drive them to the word standard.
Sequenced AFTER the word-ledger campaigns (X1–X6): the fleet campaigns
reuse every pattern the word campaigns will have finalized. Parallelism:
WIRE tasks are file-disjoint per app (apps/web/apps/<app>-leptos/) and may
run concurrently; PROBE tasks serialize on the shared dist (flock
/tmp/wo-trunk.lock — proven).

### X11 wo-complete-gate — the final audit (harness-only, 2 tasks)
- **X11-AUDIT** (flash): re-run EVERY census + gate on merged HEAD; the
  terminal-condition checklist measured (L1=0, still-lost 0-or-deferred,
  totals==scan, deploy green); a prod DOM verification of the completion
  sample (a flipped subject round-trips on prod, ODT boots on prod).
- **X11-ROADMAP** (flash): rewrite ROADMAP.md to the closed state; GATES/
  INDEX regenerate; the v1.0.0 readiness checklist (owner items named,
  not executed).

## Conflict discipline (the rules that let these run)

- **One ledger-writing campaign at a time** (census/ledger/build.py is the
  shared serial resource). Measurement-only campaigns (PROBE/REPORT into
  NEW artifact files) may run concurrently with a LEDGER campaign — the
  X-BACKCLOSE/X-ODT overlap is the precedent.
- Server-code WIRE campaigns run in parallel only when file-disjoint
  (shape serializer parts ≠ dialog ops ≠ plugin infra ≠ per-app dirs);
  af merges to main keep clean.
- The shared dist serializes builds with `flock /tmp/wo-trunk.lock`;
  probes verify dist mtime > HEAD or rebuild.
- Every campaign: plan doc committed + pushed BOTH remotes BEFORE launch;
  floors grounded by a real mini-probe or a quoted measured base; honest
  STOP-and-report on unreachable floors.

## The execution order (dependency-true)

```
X-ODT (running) ──→ X6 wo-odt-serde
X1 l1-close ─→ X2 l2-terminal ─→ X3 shape-persist ─→ X5 plugins-ai
                                 └→ X4 dialog-depth-2 (parallel with X3)
X1..X6 (word terminal) ─→ X7 pdf ─→ X8 sheet ─→ X9 presentation ─→ X10 visio
all ─→ X11 complete-gate ─→ v1.0.0 readiness (owner track)
```

X1 can start once X-ODT's harness tasks finish (the ledger-writing
serialization rule); X4/X5 start after X2 (they consume the re-tiered
register). The fleet block is the long pole: budget it as four
word-campaign-scale efforts.

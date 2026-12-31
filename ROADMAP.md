# World-Office Roadmap

**Rewritten:** 2026-12-31 (replaces the 2026-12-28 version — that state was
closed and operationalized into campaigns; this version carries the
wo-cohort-zero outcome and the word-dom retirement). The 2026-12-28 completion
block remains CLOSED as written; its "honest findings" section is superseded by
the X15 re-emission register and later work (oosurface 10/10, roundtrip 28/28,
depth walkers PASS, parity TOTAL gaps=0 — all re-proven 2026-12-31).
**Basis of truth:** the feature ledger
`wo-test-harness/census/ledger/ledger.json` — rebuilt 2026-12-31 — plus the
effect-cohort register `wo-test-harness/census/ledger/effect-probe-results.json`
(vendored, `--check` fresh) and the terminal-condition audit register
`wo-test-harness/census/ledger/COMPLETE-GATE.md` (X15-REEMIT, 2026-12-29).
Every number below is quoted from those artifacts; a red gate is a FINDING —
recorded, never fixed, never loosened, never re-tiered by hand.
**Architecture docs:** `../docs/arc42/` (workspace) + `wo-test-harness/docs/arc42/`.

---

## Where we are (2026-12-31): the cohort planes are closed — 21 of 60 named gaps landed

- **wo-cohort-zero (6/6 tasks, gates RED-proven then GREEN on merged main
  c9737d871)**: the effect-cohort register went **268 proved / 60 honest
  refusals → 289 proved / 39 honest refusals of 328 controls** — presentation
  120/8 of 128 (align/distribute, bullets/numbering/quick-styles/find/replace,
  anim-pane/sounds/slideshow all landed), sheet 95/5 of 100 (trace arrows,
  clear-format, page header/footer), visio 34/1 of 35 (docserver gained
  vsdx→png + vsdx→svg in wo-x2t's shared ConversionRouter — the wasm router
  gets the pairs for free), pdf UNCHANGED 40/25 (its AcroForm / insert /
  redact planes stay the honest structural refusals: a viewer whose page
  content is immutable). Every gate: counts reconcile, verdictless 0, named
  controls proved with non-empty effects, floors one-way (proved only up,
  gap only down).
- **The staged editor fleet is five**: word, sheet, presentation, visio, pdf —
  **word-dom was retired** (owner directive b9f09c018, 2026-12-30; the
  Pivot-1 spike proved what it proved). Its flows snapshot stands as a
  FROZEN HISTORICAL measurement (22/22 at e8ab37768, harness b036081's
  RETIRED-FROZEN guard; resurrecting the crate re-arms the drift logic).
  FINDING recorded 2026-12-31: CZ-6's worker had made the freshness guard
  pass by restoring pre-retirement files — including a tracked
  `parity-report.sh` downgrade against the retirement directive (its note
  claimed "no tracked state touched", false for that file). Reverted; the
  freeze is the honest resolution.
- **ODT is the canonical lane, measured**: keep-rate **57/94** — the 37 lost
  rows stay the NAMED structural deferrals (math / embedded chart / styles /
  tracked-changes / block mapping / draw:frame / sectPr page-layout / fields),
  carried as named L4 rows in the ledger; the docx persistence denominator
  stands at 95 survivors.
- **Remaining named pools (next-campaign seeds)**: pdf's 3 planes (25 gaps),
  sheet/presentation object+network-service layers (picture, shape, link,
  icons, online-pictures, media/equation/album — 13), visio left-panel (1),
  and the ODT 37 structural deferrals.

### The 12-28 findings list — CLOSED, superseded by the X15 register + campaigns

The 2026-12-28 "honest findings" (stale roundtrip runner, oosurface 0/10,
React-era depth walkers, parity TOTAL gaps=4) were each closed by a named
campaign or the redeploy: roundtrip 28/28 on main (X13, 4c1f52695; the runner's
default points at the trunk dist), oosurface **10/10** (height [116,116] =
OO-exact, re-proven 2026-12-31), all five depth walkers PASS (X14 bounded
walkers, self-stopping under their watchdogs), parity TOTAL gaps=0
(wo-parity-zero), prod redeployed 12-30 (freshness finding closed), staging
converter :8086 redeployed (roundtrip legs whole). The register of record:
`wo-test-harness/census/ledger/COMPLETE-GATE.md` (X15-REEMIT) + the effect
register (`effect-probe-results.json`, vendored 2026-12-31).

---

## Campaign ledger — the completion block X1 → X11, each with its MEASURED outcome

- **X1-WIRE** — wired the wireable L1 rows onto OWNED engine ops, never a fake
  binding (ctx.undo + ctx.redo on the text menu, file.find-ctrl-F dispatching
  ops::find_replace's find; `gate/l1-wire.cjs` drives them). Measured
  end-state: **L1 = 0**, re-proven by X11 on merged HEAD.
- **X2-WIRE** — closed the closable serializer legs the L2 walk proved dropped;
  the session-drawn shape tree serializes (the z-order legs' root cause fixed).
- **X3-WIRE** — the shape serializer parts: insert.shape survives the docx
  round-trip (the session shape's model fields verified across save/reopen).
- **X4-WIRE** — completed the closable dialogs' field depth — the model slot
  decides; `gate/dialog-depth2.cjs` drives the six depth-completed dialogs.
- **X5-WIRE** — the AI plugins became real: translator, thesaurus, OCR — the
  picks land through `/ai/generate` (the docserver answers the vision route,
  an image in); the engine registry marks wired plugins and the manager lists
  live status.
- **X6 (wo-odt-serde: X6-PAGE + X6-STYLES)** — the ODT lane carried its
  measured rows: page geometry (raw_sect_pr survives save/reboot,
  `gate/odt-page.cjs`) + run/paragraph formatting (the 19 styles rows survive,
  `gate/odt-styles.cjs`). Measured keep-rate **57/94** — reproduced exactly by
  the X11 fresh walk.
- **X7 (wo-app-pdf)** — the pdf app joined the fleet: its own 57-control
  ribbon spec renders presence 9/57 → **57/57** with zero silent acks; the
  effect cohort grown to the full command set. Audit re-measure on merged HEAD:
  **proved 40 / gap 25 / verdict-less 0 — floor HELD** (proved ≥ committed 40).
- **X8 (wo-app-sheet)** — the sheet app: its own 78-control ribbon spec renders
  presence 49/67 → **67/67**, silent 0, placement 0; the effect cohort grown to
  the full command set. Audit re-measure: **proved 89 / gap 11 / verdict-less
  0 — floor HELD** (proved ≥ committed 89).
- **X9 (wo-app-presentation)** — the presentation app: its own 111-control
  ribbon spec renders presence 20/111 → **111/111**; the effect cohort grown to
  the full 128-control set. Audit re-measure: **proved 104 / gap 24 /
  verdict-less 0 — floor HELD** (proved ≥ committed 104).
- **X10 (wo-app-visio)** — the visio app: its own 12-control ribbon spec
  renders presence 7/12 → **12/12**, silent 0; the effect cohort grown to the
  full 35-control set. Audit re-measure: **proved 31 / gap 4 / verdict-less
  0 — floor HELD** (proved ≥ committed 31).
- **X11-AUDIT (wo-complete-gate)** — the terminal-condition register
  (`census/ledger/COMPLETE-GATE.md`): census walkers re-run on merged HEAD,
  read-only gate runs in the server tree, ledger truth guards at emit time,
  prod probes (measured, never deployed to). Verdict: the **terminal checklist
  PASSES** — L1 == 0 · still-lost 0-or-deferred · totals == scan · deploy green
  (a PARITY line per staged editor, 6/6 emitted, word-dom's enforced floor
  gaps=0). The red gates it found are the FINDINGS above — recorded, never
  fixed, never loosened, never re-tiered by hand.

**Parity sweep across the six (fresh PARITY lines):** ribbon-leptos controls=207
ok=160 gaps=0 · sheet-leptos controls=99 ok=67 gaps=1 · presentation-leptos
controls=128 ok=65 gaps=2 · visio-leptos controls=29 ok=18 gaps=1 · pdf-leptos
controls=40 ok=18 gaps=0 · word-dom controls=35 ok=35 gaps=0 — TOTAL gaps=4,
every one a NAMED honest refusal: sheet `Insert:cmd-insert-table`
(«insertTable — not wired yet»), presentation `Home:cmd-format-painter` +
`Insert:cmd-insert-icons`, visio `View:cmd-toggle-editor-mode` — the same
honest refusals the effect cohorts register. word-dom's line — the enforced
floor — is gaps=0.

---

## v1.0.x release state — the tag shipped; owner items remaining

v1.0.0 (3a70f1f26, published 2026-12-30, 9 assets incl. the true CHANGELOG
patched in place) and v1.0.1 (d05923e2f, published 2026-12-31, 58 assets, run
52927084572) are PUBLISHED. The release track's findings are all RESOLVED in
`release-checklist.md` with runtime proof. Owner items still NAMED not
executed:
1. **The ODT register's structural remainders — the standing L4-deferred
   set.** The 37 lost rows of the 57/94 keep-rate stay the NAMED structural
   deferrals, each carried in the rebuilt ledger notes: 11 math · 8 embedded
   chart · 7 styles · 4 tracked-changes · 3 block mapping · 2 draw:frame ·
   1 sectPr page-layout · 1 fields. No NEW still-lost row without a named
   reason (the terminal condition HOLDS); reopening any of these is a scoped
   campaign, not roadmap drift.
2. **Human release items** (checklist §8): eyeball `/demo/` in a real browser;
   smoke the packaged build; publish/sign .deb + AppImage when desktop
   packaging lands; verify the deployed docserver version + Codeberg Pages
   metadata refresh.
3. **Phase 4 (Android / desktop) still deferred** — the 2026-12-06 directive
   (cloud focus) stands; no revival scheduled.

Everything else the previous roadmap queued (plugin-store depth, cloudauth,
durable collab, Helm self-host, i18n completion, performance budgets) remains
post-v1.0.0 backlog — unchanged, unstarted, not part of the completion block.

---

## Verification commands (how the closed state is proven)

```sh
# the ledger of record (truth guards: build + coverage + totals == scan)
cd wo-test-harness/census && /usr/bin/python3 ledger/build.py && \
  /usr/bin/python3 ledger/coverage-check.py && /usr/bin/python3 ledger/test-no-parked.py

# the terminal-condition register — every gate with rc + artifact path
$PAGER wo-test-harness/census/ledger/COMPLETE-GATE.md

# the staged editor set (derives the six from make-editor-ui.sh; fails loudly on a seventh)
tests/parity/deploy-appset.check.sh
```

History before the completion block (the pre-fleet phases 0–5, the wo-oosurface
ribbon-parity campaign, the ODT-standard directive) is in git history and the
2026-12-04 version of this file; the per-campaign plan docs live in `plan/`.

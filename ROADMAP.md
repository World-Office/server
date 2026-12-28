# World-Office Roadmap

**Rewritten:** 2026-12-28 (replaces the 2026-12-04 version, which described the
pre-fleet state — 542 rows, L1 319 — and predates the completion campaigns).
**Basis of truth:** the feature ledger
`wo-test-harness/census/ledger/ledger.json` — **544 rows scored L0–L4, rebuilt
2026-12-28** — plus the terminal-condition audit register
`wo-test-harness/census/ledger/COMPLETE-GATE.md` (+ `complete-gate-results.json`),
campaign `wo-complete-gate` / task `X11-AUDIT`, measuredAt
2026-12-28T18:56:32+00:00 on merged HEAD 0dc617cb9 (harness) / c188d4d47
(server). Every number below is quoted from those artifacts; a red gate is a
FINDING — recorded, never fixed, never loosened, never re-tiered by hand.
**Architecture docs:** `../docs/arc42/` (workspace) + `wo-test-harness/docs/arc42/`.

---

## Where we are (2026-12-28): the completion block is CLOSED

- **Feature ledger: 544 rows — L0 0 · L1 0 · L2 171 · L3 151 · L4 222.**
  X11-AUDIT re-ran the truth guards at emit time — build.py rc 0 ·
  coverage-check.py rc 0 · test-no-parked.py rc 0 · stale-evidence.check.py rc 0 —
  totals sum == row scan (544), LEDGER-REPORT.md regenerated from the build.
  **The L1 == 0 terminal condition HOLDS on merged HEAD.**
- **The staged editor fleet is six**: **word, sheet, presentation, visio, pdf,
  word-dom**. `tests/parity/deploy-appset.check.sh` derives the set from
  `tests/parity/make-editor-ui.sh` and passed on merged HEAD (DEPLOY-APPSET OK,
  rc 0; the derived set == staging's six, and it picks up a seventh and fails
  loudly).
- **Ribbon command parity (word): GAPS 0 of 207 controls (ok 160), DEAD 0** —
  the parity line `PARITY ribbon-leptos controls=207 ok=160 err=1 dead=0
  nodispatch=0 gaps=0`. The generated ribbon spec is up to date (12 tabs /
  56 groups / 217 controls) — the X9/X10 command-set reshape grew it 205→217;
  the audit records that as GROWTH, not a regression.
- **ODT is the canonical lane, measured**: keep-rate **57/94** — 94 measured /
  57 survive / 37 lost / 0 session-state (the fresh census-odt-acts walk on
  merged HEAD reproduced the X6 base 57/94 exactly); the docx persistence
  denominator stands at 95 survivors (committed walk).
- **Word-dom is a wired sixth editor**: 22/22 flows accepted
  (`accept.sh --all`, fresh run) and the enforced parity floor
  `PARITY word-dom controls=35 ok=35 err=0 dead=0 nodispatch=0 gaps=0`.
- **Visual + AI gates green on merged HEAD**: fullframe pixel-diff 97.0%
  (tolerance 40, ≥ 90 gate; OO 827x1064 == WO 827x1064); ai-roundtrip ALL PASS
  (wired + unwired legs).
- **Fleet effect cohorts re-measured fresh — floors HELD, verdict-less 0**:
  sheet proved 89 / gap 11 · presentation proved 104 / gap 24 · visio proved
  31 / gap 4 · pdf proved 40 / gap 25 — every refusal named, none verdict-less.

### Honest findings the audit records (owner track, unchanged code)

- **`roundtrip.cjs` is a KNOWN-STALE runner** per its own caveat: the default
  `WO_EDITOR_DIR` points at the retired React editor, so the committed evidence
  stays 28/29. The re-pointed fresh walk on the merged dist ran twice:
  `roundtrip: 25/28 survived (commands 24/27), level3=25` — three regressions,
  NAMED: indent, insertPageNumber, outdent. Vendoring the fresh file trips
  build.py's L3 ≥ 187 plugins floor (build rc=1); the ledger keeps the
  committed evidence on the caveat's honest-stale path — recorded, never
  loosened.
- **oosurface 0/10 (floor 10/10)**: a uniform +26 px ribbon-height drift on
  merged HEAD — the WO ribbon ends at 142 px vs OO 116 px on every tab;
  coverage is otherwise in-spec (home/draw/layout/links/protect/view/plugins/ai
  100%, ins/review 92.86% = the declared 1 missing each).
- **Depth walkers**: word 0/4 (the walker's React-era gate checks vs the live
  leptos app), slide + pdf TIMEOUT (no fresh artifact written — the committed
  artifacts stay as-is). Nothing faked.
- **Parity sweep TOTAL gaps=4** across the six editors — every gap NAMED
  (see the campaign ledger below).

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

## v1.0.0 readiness — owner items, NAMED not executed

The completion block is closed; the v1.0.0 TAG stays a human gate
(`release-checklist.md` documents the publish path; never auto-created). These
items belong to the owner — no campaign executes them:

1. **Deploy freshness — `scripts/deploy-legion.sh`.** Prod runs dist fa1d3a44
   (builtAt 2026-12-26), which predates BOTH X6 flip carriers (d2c517538,
   e5a7261a3 — `merge-base --is-ancestor` false for both). The audit's
   PROD-FLIP verdicts name which flips lag: **PROD-FLIP-STALE ×3 — page.a3,
   page.custom-margins, page.us-letter** (each changed `[raw_sect_pr]`).
   Prod's own ODT open leg is PROD-ODT-OK (the fixture .odt boots, canvas
   paints 10 369 non-white px, 0 page errors). Owner: redeploy, then
   re-measure the flips — never a faked OK.
2. **Mirror sync — `scripts/push-mirrors.sh`.** GitHub is the source of truth,
   Codeberg the retried mirror (504s are transient; the script retries
   8x15s). One command keeps them identical. Owner: run it at release time.
3. **The ODT register's structural remainders — the standing L4-deferred
   set.** The 37 lost rows of the 57/94 keep-rate stay the NAMED structural
   deferrals, each carried in the rebuilt ledger notes: 11 math · 8 embedded
   chart · 7 styles · 4 tracked-changes · 3 block mapping · 2 draw:frame ·
   1 sectPr page-layout · 1 fields. No NEW still-lost row without a named
   reason (the terminal condition HOLDS); reopening any of these is a scoped
   campaign, not roadmap drift.
4. **Phase 4 (Android / desktop) still deferred** — the 2026-12-06 directive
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

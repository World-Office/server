# Campaign plan: wo-persist-plane (X-PERSIST) — the document survives the save

Measured 2026-12-22 on `fe472753d` (server) / `7bf5fd5` (harness), after
X-CTX2 closed the ctx cluster. Ledger: 544 rows, L0 0, L1 215, L2 237,
L3 51, L4 41, totals field == row scan.

## Why this campaign

X-CHART3 proved the save→reload lane for the chart plane (19 rows →
L3:17). X-CTX2 just promoted the ctx rows to L2 with quoted model diffs.
The biggest honest block is now the **L2 tier itself: 237 rows** —
shortcut 99, page 37, ctx 29, insert 15, formatting 13, review 12,
table 4, file 6, statusbar 4, references 3, protect 2, view 2 — every one
asserted by the parity CONTRACT (the op acts) but never proven to survive
the editor's own save→reload cycle. L2 is "the op acts"; L3 is "the
mutation survives the document round-trip". The promotion machinery
(chart3 + ctx2 merges in build.py) is proven; the save lane is proven;
the floor below is grounded by a measured sample run today.

## Measured grounding (the sample that sets the floors)

A local probe (this machine, the WIRE dist of `4e8848682`, the house
save lane: bindings import → live-handle discovery →
`serialize_document` → `dist/<saved>.docx` → `?doc=` reboot) mutated a
fresh document through the app's own affordances — click `.page canvas`
at (120,220), type text, Ctrl+A, Ctrl+B, Ctrl+I, the Home align-left
and bullet-list buttons — then saved and rebooted:

    {"savedBytes":7076, "textSurvives":true, "boldSurvives":true,
     "italicSurvives":true, "pageErrors":0}

3/3 attempted mutations survive the round-trip. The lane generalizes;
the sample is the floor's proof, not hope. (Sample rig: /tmp/xp-sample.cjs.)

## Scope — the honest minimum

**In:** a single broad acts probe that walks the L2 tier: for each row,
mutate through the row's OWN affordance (shortcut rows: the keybinding
pressed; page rows: the page-setup control; ctx rows: the menu item;
insert rows: the insert control; review rows: the comment/track-changes
control), then the proven save lane, then the `?doc=` reboot, and
verdict: `survives` (the reloaded model carries the mutation, quoted
before/after diff) or `lost` (quoted diff of what dropped) or
`session-state` (the row's op never writes the document model — zoom,
statusbar, view toggles — honestly kept L2, the reason recorded). The
LEDGER merge promotes `survives` rows L2→L3 with provenance-gated
evidence and re-judges the rest with honest reasons.

**Measurement-only — no server code.** If the probe finds real
persistence bugs (mutations lost), they are recorded as honest `lost`
verdicts with the quoted diffs — a named follow-up campaign (serializer
fixes), never silently faked, never fixed inside this campaign. The 15
no-evidence shortcut L1 rows (copyformat, pasteformat, zoom100,
inserthyperlink…) are ALSO out of scope — a possible X-SC-WIRE follow-up.

**Named deferrals:** session-state rows (zoom/statusbar/view) stay L2
with the honest reason; the file L2 rows that are contracts not
mutations get re-judged honestly; the ODT lane (saveFile) is not the
persistence lane here — docx is, the X-CHART3 decision.

## Tasks (serial: PROBE → LEDGER, cascade glm-54 → glm-flash, harness-only)

1. **X-PERSIST-PROBE** (wo-harness) — the measurement: build
   `census/census/census-persist-acts.cjs` in the house style — READ
   census/census/census-chart3-acts.cjs FIRST (the save lane lives
   there: jsFile discovery, live-handle scan 1000..1200,
   `serialize_document(handle)`, the `?doc=` reboot, the honest
   no-gesture truth about `saveFileDocx` — it has no page control and
   standalone hands its bytes to no download, so the bytes leave through
   the app's OWN module export, the exact wasm arm `Doc::to_docx`).
   Walk ALL 237 L2 rows from the ledger: seed the row's target (the
   `.page canvas` click at (120,220) + typing — the ctx2 pattern),
   mutate through the row's own affordance, save, reboot, verdict
   (`survives` / `lost` / `session-state`) with the quoted model diff.
   Include the CONTROL: a pure session-state mutation (zoom or the
   caret) must NOT survive the reboot — proving survival comes from the
   saved file, not the session. Floors: every L2 row measured (verdict
   or honest reason), ≥25 rows `survives` (the grounded sample proved
   3/3; the shortcut formatting families + page setup + ctx promotions
   + insert rows carry far more), the artifact
   `census/census/census-persist-acts.json` tagged `wo-persist-wire`,
   dist mtime > HEAD, zero page errors.
2. **X-PERSIST-LEDGER** (wo-harness) — the promotion: build.py gains
   the persist merge (the proven pattern, gated on
   `via: 'wo-persist-wire …'`): `survives` rows promote L2→L3 with
   "L3 roundtrip ok [persist]: docx save→reload keeps the mutation
   (wo-persist-wire census-persist-acts artifact)"; `lost` rows stay L2
   with the honest quoted diff (the documented-gap register);
   `session-state` rows stay L2 with the honest reason. No level drops,
   no row-count change. Floors: 544 rows, L0=0, **L3 ≥ 76** (51 base +
   the 25-row probe floor — derived, never inherited), ≥20
   `wo-persist-wire`-tagged rows, the three checks green, deterministic
   same-day rebuild, GATES.md note.

## RED proofs (measured on the base today)

- `census/census/census-persist-acts.json` — **does not exist**.
- L3 = **51 < 76** (the promotion floor).
- build.py has no persist merge (grep `persist` in build.py = **0**).
- GATES.md has no persist note (grep = **0**).
- The grounding sample above: **3/3 mutations survive** — the lane works,
  so the floors are reachable, not aspirational.

## Standing discipline (carried from every prior campaign)

Worker prose carries: DO NOT push — af merges; commit progress often;
`/usr/bin/python3`; `fuser -k <port>/tcp` never `pkill -f` (it
self-matches); no pinned ports; the live-DOM boot sequence (status
`ready|engine` → `woSetEditMode(true)` → the right tab); the `.page
canvas` click seeding; honest measurement on LOCAL builds only; `git
add -f census/census/`; gates `cd "$(git rev-parse --show-toplevel)"`;
one probe run per tool call (the long run hangs the pipe — nohup + log);
floors are DERIVED FROM MEASUREMENTS, never inherited from stale plans
(the X-CTX2 lesson: three honest merges deadlocked on an agenda's stale
39; if a floor here is genuinely unreachable after honest work, STOP and
report the measured number — do not loosen it silently); build.py
determinism is day-scoped (quote same-day shas only).

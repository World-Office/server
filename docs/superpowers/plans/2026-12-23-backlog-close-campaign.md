# Campaign plan: wo-backlog-close (X-BACKCLOSE) — the serializer earns its gaps, the keyboard earns its bindings

Measured 2026-12-23 on `14de66320` (server) / `fd063b7` (harness), after
X-PERSIST closed the L2 persistence tier. Ledger: 544 rows, L0 0, L1 215,
L2 143, L3 145, L4 41 — totals field == row scan, checks green.

## Why this campaign

X-PERSIST measured the L2 tier's persistence and left two honest
registers: the **17 lost rows** (mutations that ACT — quoted `ok`
statuses — but drop on the docx round-trip) and the **121 session-state
rows** (honestly terminal at L2). On top of that sit the L1 remainder's
provable rows: **15 no-evidence shortcut rows**, the **file L1 18** and
**insert L1 13** (many carrying stale React-era "L2 acts (contract
PASS)" evidence that the Leptos port never re-measured — the X-CTX2
stale-row pattern). This campaign closes the provable backlog in one
wire→probe→ledger pass.

## Measured grounding

- **The 17 lost rows** (X-PERSIST's artifact, quoted): comments
  (add-comment, comment, delete, resolve), edit-header, footnote,
  insert-page-number (PAGE field), theme colors, hyphenation ×3,
  watermark, track-changes setting, TOC + update-toc, display-mode.
- **The serializer infrastructure EXISTS**: wo-ooxml carries
  `serializer/parts/{comments,headers,settings,theme}.rs` — package.rs
  writes `word/comments.xml` when `!body.comments.is_empty()` and the
  parser reads comments + comment_anchors back. The gaps are specific
  legs (the model's write path, the parse-back, the field encoding) —
  NOT missing parts. The WIRE diagnoses each row's broken leg with the
  probe's quoted evidence as the map.
- **The binding table exists**: `shortcuts.rs` (S-WIRE) — each combo
  dispatches the SAME ribbon command its button does through the command
  bus; a name nothing answers is a FAKE binding (tested). The 15
  no-evidence shortcut rows wire here (only onto existing commands) or
  defer by name (the module already records the honest no-ops:
  CopyFormat Ctrl+Alt+C, F9 update-fields, Ctrl+T equation).
- **The ops registry greps**: blankPage / textFromFile / insertSectionBreak
  / toggleTrackChanges / insertPageNumber exist in the spec; copyFormat /
  pasteFormat / zoom100 / updateFields / insertHyperlink / insertEquation /
  saveAs / downloadAs / protectDocument do NOT (honest deferrals unless a
  valued/alternate form exists — the worker greps, never assumes).
- **The save lane is proven** (X-CHART3 + X-PERSIST + today's grounding
  sample): text/bold/italic survive `serialize_document` → `?doc=`
  reboot. One grounding trap re-measured today: there is NO `#tab-review`
  — the review affordances (#add-comment, #track-changes) live under
  **#tab-collaboration**; and tabs overflow into the overflow menu on
  narrow viewports (use the ctx2 `ensureTab` pattern + a wide viewport).

## Scope — the honest minimum

**In (wo-server WIRE):**
1. **The 17 serializer gaps**: for each lost row, grep the op's model
   write → the serializer part → the parser round-trip; close the broken
   leg so the mutation survives `serialize_document` → `?doc=` reboot.
   A per-subject round-trip gate proves each fix RED→GREEN.
2. **The 15 shortcut rows**: add `Binding`s to `shortcuts.rs` ONLY where
   the command exists (grep `spec.rs` + the ops modules first); the
   module's fake-binding test stays green. The rest defer by name
   (measured: no op answers them).

**In (wo-harness PROBE):** re-run the FULL persist walk — the 95 X-PERSIST
survivors MUST still survive (the serializer was touched: zero
regressions allowed, a drop is a real finding to resolve, never a
re-judge), the 17 lost rows re-measured (the flips), the 15 shortcut
rows measured through their PRESSED bindings (act + persist), and the
file/insert L1 rows re-measured (stale React-era evidence replaced by
fresh acts).

**In (wo-harness LEDGER):** promote — flipped rows L2→L3 with
provenance; shortcut rows that act L1→L2, that act AND persist L1→L3;
file/insert rows honestly re-judged (act→L2, persist→L3, honest
no-op/secure-context reasons for the rest). No drops, no row-count
change.

**Named deferrals (never faked):** the session-state shortcut rows
(navigation/view bindings — X-PERSIST's measured terminal register), the
clipboard trio's secure-context reason, CopyFormat's probe-invisible
arm, the no-op rows (smartart, insert-spreadsheet, openchatpanel…)
unless the worker's grep finds a real command. The 121 session-state
rows are NOT re-judged (their measured reasons stand).

## Tasks (serial: WIRE → PROBE → LEDGER, cascade glm-54 → glm-flash)

1. **X-BACKCLOSE-WIRE** (wo-server): the serializer fixes + the
   keybindings. Floors: ≥8 of the 17 lost subjects round-trip green in
   a per-subject gate; ≥4 new bindings; cargo tests green (the
   fake-binding test + the ctx2/chart suites); the honest deferral list
   in GATES.md.
2. **X-BACKCLOSE-PROBE** (wo-harness): the full re-walk. Floors: all 95
   X-PERSIST survivors still survive (zero regressions — the serializer
   changed), ≥8 of the 17 lost rows flip to survives, the 15 shortcut +
   31 file/insert rows measured with quoted evidence, control rows
   hold.
3. **X-BACKCLOSE-LEDGER** (wo-harness): the promotion. Floors: 544
   rows, L0=0, L3 ≥ 153 (145 + the 8-flip floor — derived, never
   inherited), ≥8 `wo-backclose-wire` tags, totals field == row scan,
   checks green, GATES.md note, same-day determinism.

## RED proofs (measured on the base today)

- The 17 lost rows: X-PERSIST's artifact quotes them LOST.
- The 15 shortcut rows: no evidence (empty).
- 0 of 17 round-trip gate checks exist (no gate file).
- `shortcuts.rs` binding count: measured (the gate greps it; the
  additions are the RED delta).
- L3 = 145 < 153.

## Standing discipline (carried from every prior campaign)

Worker prose carries: DO NOT push — af merges; commit progress often;
`/usr/bin/python3`; `fuser -k <port>/tcp` never `pkill -f` (it
self-matches); no pinned ports; the live-DOM boot sequence (status
`ready|engine` → `woSetEditMode(true)` → `ensureTab` — the review
affordances live under **#tab-collaboration**, there is no #tab-review;
tabs overflow on narrow viewports — wide viewport or the overflow menu);
the `.page canvas` click seeding at (120,220); honest measurement on
LOCAL builds only (rebuild the dist AFTER committing: cd
apps/web/apps/ribbon-leptos && PATH with cargo && timeout 900 trunk
build --release, dist mtime > HEAD); `git add -f census/census/`; gates
`cd "$(git rev-parse --show-toplevel)"`; one probe run per tool call
(nohup + log; the long run hangs the pipe); floors are DERIVED FROM
MEASUREMENTS — if a floor is genuinely unreachable after honest work,
STOP and report the measured number, never loosen silently (the X-CTX2
lesson); build.py determinism is day-scoped (quote same-day shas only);
a swallowed browser-side ReferenceError inside a try block (e.g. a bare
`Buffer`) exhausts the handle scan silently — keep the evaluate
callbacks free of node-only identifiers.

# Campaign plan: wo-l1-close (X1) — drain L1 to zero

First campaign of the completion roadmap
(docs/superpowers/plans/2026-12-24-completion-roadmap.md, `325c342e4`).
Base 2026-12-24: harness `b6d173c` (X-ODT closed), server `325c342e4`,
ledger 544 rows {L1 192, L2 139, L3 172, L4 41}, L0 0, totals == scan.
Deploy green (the X-BACKCLOSE serializer fixes + the ODT open are live).

## Scope — the measured 192 L1 rows

- **14 no-evidence**: references.bookmark, plugins.×7 (background-plugins,
  youtube, ocr, translator, mendeley, zotero, speech-input),
  review.thesaurus…
- **~96 explicit deferral reasons** (unshipped/does-not…) — re-tier L4 per
  the roadmap's ledger policy (L1-with-reason is not terminal).
- **~82 probe-invisible/clipboard-class** (file.copy-ctrl-insert,
  find-ctrl-f, nonprinting-characters…).

## The four tasks (serial)

1. **X1-MEASURE** (glm-flash, harness): fresh acts for ALL 192 —
   census-l1-acts.{cjs,json} in the census-acts pattern (mutated / dialog /
   noop / unshipped / probe-invisible / session-state, ≥40-char quoted
   evidence each, controls behave). Floor: ≥187/192 measured, 0 page errors.
2. **X1-WIRE** (glm-54, server): wire ONLY what the artifact proves wireable
   (grep the ops registry + spec first — a name nothing answers is a FAKE
   binding, the worst failure; bookmark/thesaurus-via-/ai/generate are the
   likely candidates). Gate: ≥3 new OWNED wirings, each ACT-OK in
   gate/l1-wire.cjs on the local dist, cargo tests green (the ownership
   test enforces no-fakes).
3. **X1-REPROBE** (glm-flash, harness): re-walk exactly the wired rows on
   the fixed dist — census-l1-reprobe.json. Floor: every wired row
   re-measured with quoted evidence.
4. **X1-LEDGER** (glm-flash, harness): the merge pass + the re-tiering.
   Decision table: mutated/dialog → L2; probe-invisible-with-act → L2;
   noop/unshipped/probe-invisible-without-act → L4 (evidence preserved);
   never demote; rows stay 544; L0 = 0. **Floor: L1 = 0** (the terminal),
   L3 ≥ 172 (no drops), L4 ≥ 141, totals == scan, checks green, GATES.md
   note, same-day determinism.

## RED proofs (measured on the base today)

- 192 L1 rows; 14 with empty evidence; the census-l1-acts artifact does
  not exist; L1 = 192 ≠ 0.
- The ops registry greps (2026-12-23): copyFormat/pasteFormat/zoom100/
  updateFields/insertHyperlink/insertEquation have NO ops (honest
  deferrals); blankPage/textFromFile/insertSectionBreak/toggleTrackChanges/
  insertPageNumber exist.

## Discipline

af merges (workers never push); plan docs pushed BOTH remOTES before
launch; floors grounded — STOP and report rather than loosen; one probe
run per tool call (nohup + log); flock /tmp/wo-trunk.lock on the shared
dist; /usr/bin/python3; `fuser -k <port>/tcp` never pkill; no #tab-review
(review affordances under #tab-collaboration); wide viewport for the tab
bar; node-only identifiers swallow handle scans.

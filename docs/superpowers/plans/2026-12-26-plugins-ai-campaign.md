# Campaign plan: wo-plugins-ai (X5) — the plugin surface becomes real

Completion roadmap campaign #5 (roadmap `325c342e4`). Base 2026-12-26:
harness `c8032fd` (X4 closed — 6 dialogs promoted, all persisting),
server `fa1d3a44d`, ledger 544 {L1 0, L2 179, L3 185, L4 180}, deploy
green. The `/ai/generate` path is wired same-origin and gated
(gate/ai-roundtrip.cjs ALL PASS) — the litellm gateway is the backing.

## The measured gap

X1's verdict on the whole plugins tier: the ops ANSWER (registers
exist, the manager/panels open) but **"no document delta"** — every row
is L2-with-a-stub-quote. review.thesaurus: the panel opens, no synonym
model wired.

## The three tasks (serial)

1. **X5-WIRE** (glm-flash → glm-54 fallback): the AI plugins real —
   - **translator**: selected text → `POST /ai/generate` (translate
     prompt) → replace/insert the result in the doc;
   - **review.thesaurus**: word at selection → synonyms → insert/apply;
   - **ocr**: the selected image → the vision model → insert text (if no
     vision model is reachable through litellm, honest defer with the
     named gap);
   - the **plugin-manager** lists the registered plugins with real
     status (≥2 live plugins).
   The gate `gate/plugins-ai.cjs` (the ai-roundtrip + dialog patterns):
   per plugin — seed doc, trigger, quoted model delta, round-trip
   survival — PLUGIN-OK <name>. Floor ≥2 plugins end-to-end + the
   manager lists them.
2. **X5-PROBE** (glm-flash, harness): the harness walk on the merged
   dist — census-plugin-acts.json: each plugin's effect + round-trip +
   the manager listing; controls (a no-op plugin row stays quoted).
3. **X5-LEDGER** (glm-flash, harness): working plugins → L3 (their
   effects are doc text — the round-trip proves persistence); the
   external-surface rows (youtube/zotero/mendeley/speech-input/
   background-plugins) → L4 re-confirmed with fresh named gaps
   (external service/clip-surface); plugin-manager per its proof.
   Floors: L3 ≥ 187, L1 = 0, rows 544, totals == scan, chart 17,
   checks, GATES.md, determinism.

## Honest deferrals expected (named in advance)

youtube (embed clip surface), zotero/mendeley (external library APIs +
auth), speech-input (mic/ASR surface), background-plugins (a plugin
runtime beyond AI calls). If a measure contradicts, the measurement
wins.

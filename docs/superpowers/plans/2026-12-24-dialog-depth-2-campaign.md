# Campaign plan: wo-dialog-depth-2 (X4) — the 27 L4 dialogs re-decided

Completion roadmap campaign #4 (roadmap `325c342e4`). Base 2026-12-24:
harness `e9f36e1` (X3 closed — the still-lost register EMPTY: shape L3,
smartart L4), server `53c54036c`, ledger 544 {L1 0, L2 179, L3 179,
L4 186}, deploy green.

## The measured scope — 27 stale L4 dialogs

The dialog-depth campaign deferred these with then-true reasons. Since
then the engine grew massively (serializer waves, fields, revisions,
references, page decor, find, bookmarks): **many deferrals are stale**.

link, font, symbol, paragraph-settings, equation, pagecolor, chart,
comment, compare, combine, textfromfile, field, speech, hr-settings,
linenumbers, find, text-to-table, dropcap, watermark, bookmark, toc,
crossref, caption, tableoffigures, margins, page-size, columns.

## The four tasks (serial)

1. **X4-MEASURE** (glm-flash, harness): fresh probe of ALL 27 on the
   current build — per dialog: the fields it exposes today vs the OO
   dialog's field set (census-oo-dialogs.cjs + census-wo-dialogs.cjs are
   the patterns), whether Apply writes the model (quoted diff), the named
   missing fields, verdict: closable-now / needs-engine / honest-defer.
   census-dialog2-acts.{cjs,json}. Floor: 27/27 probed, ≥40-char
   evidence, controls.
2. **X4-WIRE** (glm-54, server): complete the closable-now dialogs' depth
   — add the missing field(s) to the dialog contract + the ops (grep the
   model FIRST: a field whose model slot exists is a wiring gap; a field
   with no model slot needs the model extension — keep it minimal, the
   model-truth bar; NO new dialogs invented). The gate
   gate/dialog-depth2.cjs (the dialog-contract.cjs pattern): per
   completed dialog — open, set the field, Apply, quoted model effect —
   DEPTH-OK <dialog>. Floor ≥5 completions (grounded: watermark/toc/
   field/find/margins/page-size/columns/dropcap have engine legs already).
3. **X4-REPROBE** (glm-flash, harness): re-probe the completed dialogs
   (field set + model effect + the docx round-trip for model-writing
   dialogs — the house save lane) — the LEDGER's provenance.
4. **X4-LEDGER** (glm-flash, harness): completed dialogs with model
   effects → L2 (acts, depth quoted); those whose effect survives the
   round-trip in the reprobe → L3; the rest RE-CONFIRMED L4 with the
   fresh field-gap evidence (stale reasons die). Floors: dialog-L4 ≤ 22
   (27 − 5), L1 = 0, rows 544, totals == scan, chart 17, checks,
   GATES.md note, determinism.

## Honest expectations

speech (TTS) and compare/combine (revision merges at scale) are the
likely honest-defers. equation/chart depth may need-engine (the model
carries them; the dialog depth is a UI surface — partial completions
count only with a quoted model effect).

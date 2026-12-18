# Page gaps — the measured verdicts (X-PAGE-WIRE)

Source of truth: the probe artifact
`wo-test-harness/census/census/census-page-acts.json` (the `wo-page-wire acts phase
(local build)` run, 38 rows keyed by ledger feature id), re-measured post-wire by the
house probe `apps/web/apps/ribbon-leptos/gate/page-wire-probe.cjs` against the local
build. This file records, per row, whether the leptos editor already shipped the OO
surface, whether X-PAGE-WIRE wired it, or whether it is a divergence that stays out
(by design / product decision) — so the ledger task can promote from evidence rather
than guess.

The decision rule (from the campaign brief): a row is IMPLEMENTED only when the probe
proved a real absence AND the engine can express it through an existing record/preset
mechanism; a preset whose geometry the engine's record cannot carry is a PRODUCT
DECISION, recorded here and never forced with a no-op handler.

## 1. Wired this change (were real absences — the probe's absence probes)

OO's Layout ▸ Size menu lists thirteen paper presets; the panel offered exactly
`[A4, A3, Letter, Legal]`. Nine were pure presets over the engine's existing
`PAGE_SIZES_PT` mechanism, so they are wired (commit `feat(X-PAGE-WIRE): wire the
nine OO Size-menu presets`):

| ledger row | OO caption | wired as | Word-canonical `w:pgSz` (twips) |
|---|---|---|---|
| `page.a5` | A5 | panel button + Size-dialog preset, `pageSize ok (A5)` | 8391 × 11906 |
| `page.b5` | B5 | same | 10318 × 14570 |
| `page.envelope-10` | Envelope #10 | same | 5940 × 13680 |
| `page.envelope-dl` | Envelope DL | same | 6236 × 12472 |
| `page.tabloid` | Tabloid | same | 15840 × 24480 |
| `page.tabloid-oversize` | Tabloid Oversize | same | 15840 × 25920 |
| `page.roc-16k` | ROC 16K | same | 11170 × 15591 |
| `page.envelope-choukei-3` | Envelope Choukei 3 | same | 6803 × 13323 |
| `page.super-b-a3` | Super B/A3 | same | 18720 × 27360 |

The twips are the Word/OO canonical values (they were measured in this repo's own
React-era parity contracts, `tests/parity/word-parity-contracts.json`, as the
`.page-setup[data-page-w=…]` markers), and the points in the table are exactly
twips ÷ 20 — so the geometry record the presets apply persists the document's
canonical `w:pgSz`. Engine test `page_size_table_matches_word_twips` pins the round
trip; ribbon test `sizes_and_sizes_pt_are_one_table` pins SIZES ≡ SIZES_PT and the
same twips; the in-repo gate probe `gate/page-setup.cjs` clicks A5 and Envelope DL
and judges the canvas (559×794 / 416×831 px).

## 2. Not gaps — already shipped (the probe measured them acting)

These rows were measured with a real control, real gesture, real effect; nothing to
wire:

* `page.size`, `page.margins`, `page.columns`, `page.orientation`, `page.breaks` —
  the tab:layout openers (panel/dialog opens, geometry contract).
* `page.narrow` / `page.normal` / `page.moderate` / `page.wide` — the margin presets;
  the leptos panel labels them by their inches (`0.5 in` … `2 in`), the SAME presets
  OO's menu captions — a labelling divergence only, both surface the same four
  geometries.
* `page.us-letter`, `page.us-legal`, `page.a4`, `page.a3` — the four boot size
  presets (mutated: geometry moved).
* `page.custom-margins`, `page.custom-page-size`, `page.custom-columns` — the DD-PAGE
  and DD-COLUMNS dialogs (they refuse honestly on a record-less document, apply a
  full geometry/columns record once seeded).
* `page.one`, `page.two`, `page.three` — the column counts through the Columns
  dialog.
* `page.align`, `page.group`, `page.merge-shapes` — the Arrange ops acked
  (`alignObjects` / `groupObjects` / `mergeShapes ok …`; the probe's shape seeding
  could not put two shapes in the selection — the insert convention selects only the
  new shape — so the ack, not a tree mutation, is the measured effect).

## 3. Control ships, the probe could not drive it (not gaps either)

* `page.wrapping` — `#wrapping` opens the shapes panel and accepts a mode; the probe's
  seeded shape never landed in the tree, so the apply had no target. The control and
  the engine `set-shape-wrap` op exist; the probe limitation is recorded in the
  artifact's evidence.
* `page.bring-forward`, `page.send-backward` — same selection gate (acked=None in the
  artifact because nothing was selected to reorder). The ops exist and ack.

## 4. Divergences — recorded, deliberately not wired

* `page.left` / `page.right` (OO Columns ▸ Left / Right): PRODUCT DECISION. OO's
  one-side layouts are two columns with UNEQUAL widths; the engine's column record
  (`SectPrCols`: count, spacing, divider, ONE width for all columns —
  `wo-ooxml::DocxBody::set_cols_tw`) cannot express per-column widths, and the layout
  packs `num` columns at that one width. Wiring Left/Right would mean a new engine
  capability (a widths list through `set-cols-tw`, the layout packing, the dialog's
  read half), not a preset — recorded here per the probe discipline instead of being
  faked.
* `page.line-numbers`: the OWNED-command honest register. `lineNumbers` acks with
  `pending: the engine has no line numbering` (`gap("set-line-numbers")` in the
  engine's op family) — the refusal IS the shipped state, not a gap to paper over.
* `page.page-color`: the swatches open and pick, and the engine refuses honestly
  (`pageColor failed — …`): it has no page-background record. Same honest-Err
  register.

## 5. Where the evidence lives

* Pre-wire (the probe phase): `wo-test-harness/census/census/census-page-acts.json`,
  `via: "wo-page-wire acts phase (local build)"` — 38 rows.
* Post-wire (this change, local build): the same artifact's nine size rows re-measured
  by `gate/page-wire-probe.cjs` (merged with `via: "wo-page-wire wire phase (local
  build)"`, the pre-wire evidence kept as `preWireEvidence`), and the committed copy
  `tests/parity/page-wire-results.json`.

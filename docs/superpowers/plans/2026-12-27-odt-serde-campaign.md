# wo-odt-serde (X6) — close the ODT keep-rate

Written 2026-12-27 on main @ 4ebca2d0a. Seeded by the measured report in
`wo-test-harness/knowledge/ODT-PLANE.md` (X-ODT-REPORT, 2026-12-26):
the ODT lane keeps **15/94** of the docx-lane survivors; the docx lane keeps
95/95. The drop register is the task list — every row carries verbatim
lost paths. This is X6 of the completion roadmap
(2026-12-24-completion-roadmap.md): word terminal → fleet block.

## The measured base (floors derive from this, never inherited)

79 lost rows, suspected-part histogram:

| bucket | rows | fix surface |
|---|---|---|
| sectPr → page geometry | 23 | the SAVE leg never writes page layout: `wo-renderer-wasm/src/odt_bridge.rs::docx_body_to_odf` builds `page_layouts: vec![]` unless header/footer exist; `wo-odf/src/serializer.rs` has the styles.xml emitter but no pgSz/pgMar mapping. Every `page.*` row loses exactly `raw_sect_pr` → the model data is THERE (docx lane keeps them), only the ODF write leg drops it |
| run/paragraph auto-style props | 19 | `wo-odf/src/serializer.rs::collect_auto_styles` + `styling.rs` span/paragraph carriers — the save drops bold/italic/underline/color/font_size/highlight/shading/borders on the styled-span path; the reload leg (`odt_bridge.rs::odf_to_docx_body`) then reads null |
| math | 11 | no `OdfTextContent::Math` variant in the bridge; ODF math (mml) is a product of its own |
| embedded chart | 8 | no ODF chart part on the ODT side (chart lives as a c:chart frame in docx) |
| block mapping | 9 | block kind / page_break_before / outline_level / fields not carried |
| draw:frame anchored objects | 4 | text-box / text-art wrap + z-order |
| tracked-changes | 4 | accept/reject result text not carried |
| fields | 1 | hyperlink / field instruction / sequence |

The model struct `OdfPageLayout` (wo-odf model.rs:333) already exists with
width/height/margins/orientation; the parser side already reads
`fo:page-layout` from styles.xml (parser.rs:81). The gap is the **save-side
bridge**, not the model.

## Campaign shape (proven: WIRE → PROBE → LEDGER)

Two WIRE tasks (file-disjoint on the fix surface), then re-measure, then
ledger. One worker (glm-flash) is sufficient per the campaign family's
record — WIRE tasks here are serializer surgery, not new subsystems;
glm-54 stays disabled unless X6-PAGE burns 2+ attempts.

### X6-PAGE (server, WIRE, glm-flash)

Carry page geometry: `docx_body_to_odf` reads the model's `raw_sect_pr`
(or the structured page props — grep what the docx lane reads) and fills
`OdfPageLayout` (width/height/margins/orientation, twips→ODF cm conversion
must be exact: 1440 twips = 1 inch = 2.54cm); `odf_to_docx_body` maps it
back into the same `raw_sect_pr` shape the docx lane produces (the probe
compares the reloaded model, so the byte shape must match, not just the
semantics).

GATE (house style, `gate/odt-page.cjs` in the tree — READ
`gate/backclose-roundtrip.cjs` first): boot the local dist, for a
representative set of page rows (a3, us-letter, orientation-landscape,
custom-margins, columns) call the app's own
`serialize_document_to_odt` (live-handle scan, the X5 gate's pattern) →
write the .odt → reboot `?doc=` through the mimetype-sniff leg → assert
`raw_sect_pr` survives with pgSz/pgMar values EQUAL to the pre-save (not
just non-null). NODE_PATH=/tmp/wo-pw/node_modules,
PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright. Plus Rust unit
tests: a `wo-odf` roundtrip test (DocxBody-with-raw_sect_pr → odt bytes →
odf_to_docx_body → same raw_sect_pr) in `odt_fidelity_tests.rs` style.

Floor: **6/6** representative page rows survive with exact values (the
probe's page bucket is 23 rows but they share one root cause; 6 distinct
geometries prove the leg, the PROBE task proves the bucket).

### X6-STYLES (server, WIRE, glm-flash)

Carry run/paragraph formatting on the styled-span save path:
bold/italic/underline/font/font_size/highlight/color/shading/borders for
the runs the probe mutates (bold, italic, underline, font-color,
highlight-color, font-size, shading, borders, line-spacing, paragraph
properties). Same discipline: the SAVE leg (serializer.rs auto-styles +
odt_bridge span carriers) must write real ODF text-properties, and the
reload leg must read them back into the same paths the docx lane fills
(`blocks[N].runs[M].bold` etc. — the probe asserts those exact keys).
`collect_text`-adjacent span handling was touched by the reconciled
openEduSuite whitespace fix — do not regress run-boundary spaces
(the wo-odf regression tests are the guard).

GATE: `gate/odt-styles.cjs` — for formatting.bold/italic/underline,
font-color, highlight-color, font-size, shading, borders: seed known
formatting → `serialize_document_to_odt` → reboot → dump_model asserts
the exact paths carry the values. Rust unit tests mirror it.

Floor: **6/6** style rows survive (one per distinct property class).

### X6-PROBE (harness, PROBE, glm-flash)

Re-run `census/census/census-odt-acts.cjs` against the merged server dist
(flock /tmp/wo-trunk.lock for the shared build; verify dist mtime > HEAD).
Regenerate `knowledge/ODT-PLANE.md` from the new artifact — keep-rate,
comparison table, drop register — same generator discipline as X-ODT-
REPORT (no hand-copied numbers).

Floor: keep-rate **>= 57/94** (15 base + 23 page + 19 styles). This is
the arithmetic target; if the WIRE floors hold, the bucket lands whole.
Below 50/94: STOP-and-report with the register — never loosen silently.

### X6-LEDGER (harness, LEDGER, glm-flash)

Promote the fixed rows in `census/ledger/ledger.json` (ODT verdict per
row), re-tier the remainder honestly: math (11), chart (8), draw:frame
(4), tracked-changes (4) → L4-deferred BY NAME with the quoted lost
paths as probe evidence (the docx precedent: OO's diagram/math data
models are products of their own; document, never fake). Block-mapping
(9) and fields (1) rows: close or defer per the fresh register.

Floor: every lost row in the NEW register carries either an L3-ODT
promotion or a named L4 deferral with quoted evidence; L1-ODT = 0.

## Sequencing and conflict discipline

- X6-PAGE and X6-STYLES are file-adjacent (serializer.rs, odt_bridge.rs,
  odt_fidelity_tests.rs) — run them **SERIALLY** (deps: STYLES ← PAGE),
  the branch-base staleness lesson: a rejected styles branch must not
  grep a page-bridge that main hasn't merged yet.
- X6-PROBE → X6-LEDGER strictly serial (PROBE writes the register the
  LEDGER consumes).
- Ledger-writing serialization rule: no other ledger-writing campaign may
  run concurrently (the fleet block X7+ is sequenced after X6 anyway).
- Every task: plan doc committed and pushed BOTH remotes before launch
  (scripts/push-mirrors.sh); workers never push — af merges.

## Known traps to carry into the task prose

- Gates judge on output, not exit code, when the tool exits non-zero on
  expected results.
- Worktree gate discipline: dist builds under flock; mtime-derived
  assertions backdated or rebuilt; the probe verifies dist newer than HEAD.
- The save lane must leave the canvas bitmap-identical (pure read) — the
  probe asserts this; a WIRE that mutates the model to make the save pass
  will fail the probe's diff keys.
- raw_sect_pr comparison is EXACT (the probe compares pre-save vs reloaded
  strings) — the twips↔cm round trip must be lossless at the precision
  the probe uses.
- /usr/bin/python3 only for scripts; no `${...}` unescaped in accept
  strings (af runs gates via sh -c).
- The X-ODT-OPEN open leg (mimetype sniff → create_odt_model) is the
  reboot path every gate reuses — do not fork it.

## Out of scope (named, deferred by the LEDGER task)

Math (11), embedded chart (8), draw:frame (4), tracked-changes (4) stay
L4-deferred unless a later campaign builds the ODF parts. This campaign
closes the two buckets that are bridge gaps, not new data models.

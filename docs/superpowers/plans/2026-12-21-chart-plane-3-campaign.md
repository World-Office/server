# Campaign plan: wo-chart-plane-3 (X-CHART3) — the chart survives the save

Measured 2026-12-21 on `f174bbdb2` (server) / `76ef444` (harness), after
X-CHART2 closed: 544 ledger rows, L0 0, L1 240, L2 236, L3 35, L4 33; chart
cluster 19 rows — L1 3 / L2 16 / **L3 0**. Prod serves `f174dbb`
(deploy-freshness green; the Chart Elements checklist opens and toggles on
prod — PROD VERIFY OK 2026-12-21). Every number below is a measurement.

## Why this campaign

The chart plane is now **live end to end in the session**: insert-chart makes
a real document block, the renderer paints it, the eight element toggles flip
the model, wrapping and update-data act, the object ctx menu works on a
selected chart. But the chart is **session state — nothing of it survives a
save**. Two honest legs are missing, both already named by the code itself:

- parser `wo-ooxml/src/parser/parts/document.rs:220` — "No `c:chart` parse
  leg yet … the document's chart parts are not modeled — an honest empty
  list, never a guess";
- serializer — `Doc::to_docx` writes no chart part and no graphicFrame: the
  xlsx lane (`serializer/parts/charts.rs`, `serialize_xlsx_with_charts`) has
  the c:chart machinery to copy, but the word document path never calls it.

A word processor whose charts vanish on save has a chart demo, not a chart
feature. The ledger says the same: chart L3 = 0 while the L3 tier semantics
("mutation survives editor → save → reload") are exactly what this fixes.
This is the standing named deferral `word c:chart docx round-trip (L3/L4)`.

## Scope — the honest minimum

**In:** the DOCX round-trip for one chart the session inserted:
`DocxBody::charts` → chart part(s) in the package + graphicFrame in
document.xml + [Content_Types] + rels on save; the same legs read back on
load, in document order. The model round-trips verbatim: `chart_type`,
`series` (name + values), `categories`, every `show_*` flag, `gap_width`,
`legend_position`, `axis_title`, `title`, `rotation` (rotX/rotY/rotZ/persp),
`float`, `wrap_mode`, `width_emu`, `height_emu`. The `saveFileDocx` flow
("the DOCX alternative export", `ops::file.rs`) is the measured lane.

**Named deferrals (never silently faked):** chart styling/colors (`c:spPr`),
the embedded workbook (`externalData`), ODT-side chart persistence (the
canonical `saveFile` lane — a separate surface), chart numbering beyond
document order, wo-chart3d UI polish, `main`-PR flow. An unserialized field
is named in the ledger's reason, not guessed.

## Tasks (serial: WIRE → PROBE → LEDGER, cascade glm-54 → glm-flash)

1. **X-CHART3-WIRE** (wo-server, leptos-port) — the two legs + TDD:
   the round-trip unit test FIRST (`cargo test` in wo-ooxml: build a
   `DocxChart`, `to_docx`, re-parse, assert model equality — RED before the
   fix, GREEN after; the commit message quotes both runs), the serializer
   leg copying the xlsx lane's c:chart XML shape, the parser leg reading
   `word/charts/chartN.xml` + the graphicFrame anchor into
   `DocxBody::charts` in document order. Gate legs: `cargo test --lib`
   (ribbon-leptos + wo-ooxml), clippy `--workspace --all-targets -- -D
   warnings`, the register sweep (gaps 0), and a structural leg — the
   serializer AND parser document paths mention the chart legs (RED today:
   they do not).
2. **X-CHART3-PROBE** (wo-harness) — the browser proof, because cargo green
   has never proven DOM truth (X-CHART2's checklist was dead in the live DOM
   while 380 tests were green): build `census/census/census-chart3-acts.cjs`
   (house probe style), run on a LOCAL build — boot `?doc=<fixture>`,
   insert-chart, mutate the row's subject (each of the 19 chart rows: the 8
   element flags, wrapping, update-data, the chart-title/axis-title text,
   data table, rotation on the 3d path…), `saveFileDocx`, capture the
   download bytes, write them into `dist/`, boot `?doc=<saved>`, and record
   per row `survives:` — model flags + series + categories + canvas repaint
   — with a pure-reload control. Honest reasons for anything that does not
   survive (selection state, transient UI). Floors: all 19 chart rows
   measured, ≥8 `survives:true`, artifact
   `census/census/census-chart3-acts.json` tagged `wo-chart3-wire`,
   byte-identity control green, dist mtime > HEAD (never a stale bundle).
3. **X-CHART3-LEDGER** (wo-harness) — build.py gains a chart3 merge pass
   consuming the acts artifact: L2→L3 promotion where `survives:true`
   (evidence line "L3 roundtrip ok [chart]: docx save→reload keeps the
   mutation"), RE-JUDGE the stale chart reasons (the standing rule), the
   ledger rebuilt + LEDGER-REPORT.md regenerated. Floors: 544 rows, L0=0,
   chart L3 ≥ 8, chart L1 ≤ 3 (no regression), ≥10 `wo-chart3-wire`-tagged
   rows, the three checks (coverage / test-no-parked / stale-evidence)
   green, non-empty diff vs main (rev-parse discipline).

## RED proofs (before dispatch)

- WIRE structural leg: `grep -c chart wo-ooxml/src/serializer/parts/document.rs`
  → **0 today** (RED); the parser leg's own comment admits the empty list.
- PROBE floor leg: `census/census/census-chart3-acts.json` → **does not
  exist today** (RED).
- LEDGER floor leg: chart L3 = **0 < 8 today** (RED), measured from the
  committed ledger.

## Standing discipline (carried from every prior campaign)

Worker prose carries: DO NOT push — af merges; commit progress often;
`/usr/bin/python3` (the shim is broken); `fuser -k <port>/tcp` never
`pkill -f`; no pinned ports (a zombie server on 8791 cost X-CHART2 its first
probe run); the live-DOM boot sequence (status `ready|engine` →
`woSetEditMode(true)` → `#tab-insert` → `#insert-chart` →
`#tab-chart-design`); honest measurement on LOCAL builds only,
provenance-gated promotion; `git add -f` for `census/census/`; gates `cd
"$(git rev-parse --show-toplevel)"`; plan pushed BEFORE launch; one
probe-script run per tool call (the ~13-min run hangs the pipe otherwise).

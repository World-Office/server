# Campaign plan: wo-odt-plane (X-ODT) — the ODT lane earns its numbers

Measured 2026-12-23 on `607b660e5` (server) / `fd063b7` (harness). glm-5.3-flash
ONLY (all cascades `["glm-flash"]`). Harness-centric; one small server fix.

## The measured finding that seeds this campaign

The editor has TWO save formats: `saveFile` = ODT (the CANONICAL, per
ops/file.rs) and `saveFileDocx`. X-PERSIST + X-BACKCLOSE proved and are
closing the **docx** lane. The **ODT lane was never persistence-measured** —
and today's grounding run found why nothing ever noticed:

- **The ODT save works**: `serialize_document_to_odt(handle)` (wasm export,
  lib.rs:3904) produced a valid 1460-byte ODT zip — `mimetype` first entry,
  `application/vnd.oasis.opendocument.text`.
- **The ODT boot is RED**: `?doc=xodt-dbg.odt` fails with `engine: open
  failed — Failed to parse DOCX: Parse error in ooxml: Missing
  [Content_Types].xml`. Root cause: `Doc::open` (engine.rs ~line 89)
  hardcodes `create_document(bytes, "docx")` — the wasm layer FULLY
  supports ODT (`create_document(bytes, "odt")` → `create_odt_model` → the
  `odf_to_docx_body` bridge, lib.rs:1284) but the engine's open leg never
  passes "odt". **No ODT document can boot in the editor today.**

## Scope — the honest minimum

1. **X-ODT-OPEN** (wo-server): open the lane — sniff the format in
   `Doc::open` (the ODT zip's first `mimetype` entry, `application/vnd.oasis`
   — measured present) and route to "odt"; grep every `Doc::open` caller
   first (fix the root cause once in shared code); a self-contained cargo
   roundtrip unit test (create → `serialize_document_to_odt` → open the
   ODT bytes → dump_model carries the text) + the DOM gate
   `gate/odt-roundtrip.cjs` (≥2 subjects: text + bold through
   save→`?doc=.odt` reboot).
2. **X-ODT-PROBE** (wo-harness): the ODT walk — the 95 X-PERSIST docx-
   survivors through the ODT lane (mutate → save ODT → `?doc=.odt` reboot →
   verdict), the control rows, the honest keep-rate (UNFLOORED — it is the
   finding, not a gate). Artifact census-odt-acts.json + tests/parity copy.
3. **X-ODT-REPORT** (wo-harness): knowledge/ODT-PLANE.md — the per-subject
   ODT-vs-docx comparison, the ODT serializer's drop register (the seed for
   a future ODT serializer campaign), the control proofs, the traps.

**Measurement-only on the harness**: no build.py/ledger.json edits, no
GATES.md edits (conflict-free with the running X-BACKCLOSE — its PROBE/
LEDGER own those files). No promotions: the ledger merge comes only if a
future ODT campaign closes the gaps.

## RED proofs (measured on the base today)

- The boot failure quote above (the grounding run, /tmp/xodt-dbg.cjs).
- `Doc::open` hardcodes "docx" (engine.rs ~89).
- `gate/odt-roundtrip.cjs` does not exist; no cargo ODT-roundtrip test.
- `census/census/census-odt-acts.json` does not exist; `knowledge/ODT-PLANE.md`
  does not exist.

## Floors (derived from the measured base)

- OPEN: the cargo roundtrip test green; the DOM gate ≥2 subjects green
  (text + bold); cargo tests green; zero page errors in the gate.
- PROBE: all 95 docx-survivors measured through ODT (tolerance 5); the
  text smoke subject survives; the control rows behave (session-state
  drops); every verdict ≥40-char measured evidence; 0 page errors.
- REPORT: the file exists; ≥60 subjects in the comparison table; the named
  drop register; the future-campaign seed section.

If a floor is genuinely unreachable after honest work: STOP and report the
measured number — never loosen silently (the X-CTX2 lesson).

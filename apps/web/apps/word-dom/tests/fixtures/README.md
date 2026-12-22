# Round-trip fixtures (`tests/roundtrip.rs`, done-gate flow 5)

Real `.docx` documents the lossless round-trip gate opens and saves through the editor's own
`open_docx` → `current_docx` path. Measured, never assumed: every part, every picture byte, all
text, tables, the parsed model (up to relationship-id spelling) and a re-parse fixed point.

| File | Bytes | Origin | Producer |
|------|-------|--------|----------|
| `hf-gate.docx` | 37875 | `wo-test-harness/census/golden/docs/` | Microsoft Word for Mac |
| `image-gate.docx` | 40656 | `wo-test-harness/census/golden/docs/` | Microsoft Word for Mac |
| `visual-gate.docx` | 37025 | `wo-test-harness/census/golden/docs/` | Microsoft Word for Mac |
| `math-gate.docx` | 828 | synthetic (WD-ROUNDTRIP) | smallest package carrying OMML math |
| `sdt-gate.docx` | 802 | synthetic (WD-ROUNDTRIP) | smallest package carrying `w:sdt` |

`math-gate.docx` and `sdt-gate.docx` are SYNTHETIC: no document in this repository (assets
included) carries `m:oMath` or a `w:sdt`, so each is the smallest package that carries the
feature — `[Content_Types].xml` plus one `word/document.xml` (`math-gate`: a display
`m:oMathPara` paragraph and an inline `m:oMath`; `sdt-gate`: a block-level control wrapping
two paragraphs and an inline control wrapping a run). Generated once with Python's `zipfile`
(`zipfile.ZipFile(name, "w", ZIP_DEFLATED)`); the round-trip tests assert the verbatim
`m:oMath` / `m:oMathPara` / `w:sdtPr` subtrees survive the editor's open → save path
byte-exact.

`wo-test-harness` (`github.com/World-Office/wo-test-harness`) is licensed AGPL-3.0, as is this
repository, so the copies are license-compatible. They were copied unchanged (`cp -n`) so a native
test can read them; the harness itself is deprecated and is not a dependency.

The other three documents the gate uses are already in this repository and are referenced in
place: `assets/templates/sample/sample.docx` (ONLYOFFICE), `assets/demo.docx`, and
`apps/web/apps/ribbon-leptos/tests/fixture/rich-fixture.docx`.

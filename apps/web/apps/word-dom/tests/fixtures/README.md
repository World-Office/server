# Round-trip fixtures (`tests/roundtrip.rs`, done-gate flow 5)

Real `.docx` documents the lossless round-trip gate opens and saves through the editor's own
`open_docx` → `current_docx` path. Measured, never assumed: every part, every picture byte, all
text, tables, the parsed model (up to relationship-id spelling) and a re-parse fixed point.

| File | Bytes | Origin | Producer |
|------|-------|--------|----------|
| `hf-gate.docx` | 37875 | `wo-test-harness/census/golden/docs/` | Microsoft Word for Mac |
| `image-gate.docx` | 40656 | `wo-test-harness/census/golden/docs/` | Microsoft Word for Mac |
| `visual-gate.docx` | 37025 | `wo-test-harness/census/golden/docs/` | Microsoft Word for Mac |

`wo-test-harness` (`github.com/World-Office/wo-test-harness`) is licensed AGPL-3.0, as is this
repository, so the copies are license-compatible. They were copied unchanged (`cp -n`) so a native
test can read them; the harness itself is deprecated and is not a dependency.

The other three documents the gate uses are already in this repository and are referenced in
place: `assets/templates/sample/sample.docx` (ONLYOFFICE), `assets/demo.docx`, and
`apps/web/apps/ribbon-leptos/tests/fixture/rich-fixture.docx`.

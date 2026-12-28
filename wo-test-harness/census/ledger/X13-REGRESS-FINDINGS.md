# X13-REGRESS — measured findings (the three named roundtrip regressions)

Basis: branch tf/X13-REGRESS, commits 3d3b2c05f (converter half) + d5b05b856
(engine half) + 41096230d (probe scoping). The re-walk ran against a dist built
FROM those commits (flock /tmp/wo-trunk.lock; scripts/build-word-wasm.sh; dist
mtime > HEAD) and a local wo-docserver built from the same tree.

## The re-walk (the floor)

```
roundtrip: 28/28 survived (commands 27/27), level3=28
```

- WO_EDITOR_DIR = this tree's apps/web/apps/ribbon-leptos/dist (trunk release,
  built after the commits above).
- WO_CONVERT_URL = http://127.0.0.1:8137/api/conversion/convert — a local
  wo-docserver release build of the same tree (the walk's converter leg).
- indent, outdent, insertPageNumber: all three `persisted` — the FULL chain
  (editor model -> canonical ODT save -> odt->html -> html->docx -> fresh
  editor model), not the saved-package fallback.
- Fresh-model evidence (roundtrip-results.json): indent fresh paragraph
  properties carry `"ilvl": 1`; outdent fresh paragraphs all `"ilvl": 0`;
  insertPageNumber's fresh model carries the header's PAGE instruction.

## Finding 1 — the staging conversion endpoint is STALE (the audit's convert/survive losses)

The audit's fresh walk ran its converter leg against the staging endpoint
`http://192.168.42.42:8086/api/conversion/convert` (its roundtrip-results.json
records that URL). That deployment predates two converter fixes that ARE in
merged HEAD. Measured live (2026-12-28, posting the editor's own saved ODTs at
it — artifacts saved-*.odt / live-*.html):

| saved ODT   | staging endpoint (192.168.42.42:8086)            | merged wo-x2t (local docserver)            |
|-------------|--------------------------------------------------|--------------------------------------------|
| indent      | `<li></li>` empties, item text duplicated        | `<ul style="margin-left: 30px">`, text kept |
| insertPageNumber | header div ABSENT (styles.xml header read missing) | `<div class="header">` with page fields |
| outdent     | list AND duplicate plain paragraphs              | one clean flat `<ul>`                       |

So the audit's indent/insertPageNumber failures are the STALE ENDPOINT, not
merged code: the same bytes convert correctly by merged wo-x2t (pinned by the
crate's own chain tests, wo-x2t x13_roundtrip_regressions). The endpoint is a
deployed service — the in-repo fix is impossible; the redeploy is an ops
follow-up. Until it is rebuilt, a walk against it cannot see HEAD's converter.

## Finding 2 — outdent's notSurvive was a probe false positive (fixed, not loosened)

Since P2-05 the typed numbering part rides `woProbe('model')`, and its level
DEFINITIONS serialize `"ilvl": 0..8` for every generated list. outdent's
raw-string `notSurvive '"ilvl":1'` therefore tripped on a DEFINITION, never on
a paragraph — measured unsatisfiable (the walk's own model2-outdent.json: 9
definition levels, every paragraph at ilvl 0). Probes with `scope: 'blocks'`
are now tested against the model JSON up to the `"numbering"` key, which
restores the assertion's original meaning exactly: the paragraph-level veto
keeps its full strength, definitions can neither satisfy an expect nor trip a
notSurvive. Product truth verified in the engine crate: indent -> outdent
leaves every paragraph at level 0 through the engine's own DOCX save/reload
(wo-renderer-wasm x13_engine_regressions).

## Adjacent gap found and fixed while pinning the insertPageNumber chain

The html->docx paragraph builder kept only the FIRST field inline per
paragraph — the op's own "Page PAGE of NUMPAGES" header line lost NUMPAGES at
that leg. Fixed in 3d3b2c05f (one fldSimple + one typed field per field
inline). The docx->html direction still inserts only the first field inline
per paragraph (helpers.rs docx_runs_to_html_inlines) — observed, NOT touched
here (outside the walk's chain and outside this task's named scope; measured:
the same one-field insertion sat next to the fixed reader).

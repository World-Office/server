# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/).

## [Unreleased]

## [1.0.1] - 2026-12-30

### Added

- The `v1.0.0` GitHub Release is published: 2026-12-30 13:07 UTC, not a
  draft, 9 assets [release] — wo-docserver (a real ELF x86-64 binary),
  wo-v1.0.0-web-dist.tar.gz, index.cjs, index.cjs.map, index.d.cts,
  index.d.ts, index.js, index.js.map and CHANGELOG.md. The road there is
  part of the record: the first tag run failed with the release token
  resolving empty (run 52638813634) — the token was re-stored and the failed
  job re-ran green; a GitHub-side transient outage ("No server is currently
  available") then killed the publish step and left the release a DRAFT, so
  it was published manually (`gh release edit --draft=false --latest`); the
  release body was corrected the same day after softprops had attached the
  new assets to the pre-existing withdrawn release object. The findings,
  probes and unblock steps live in `release-checklist.md` §5 (d9446013a).

### Changed

- `README.md` and `AGENTS.md` brought to the five-editor truth — word
  (ribbon-leptos), sheet, slide, diagram, pdf; the retired word-dom spike no
  longer appears as an editor (050e430f3, 7c20b3a87).

### Fixed

- **Release-Payload — fix landed**: `.github/workflows/release.yml` now
  trunk-builds the five editor bundles (word/ribbon-, sheet-,
  presentation-, visio-, pdf-leptos) in the web job and ships them as
  release assets, with the upload glob corrected to `apps/web/apps/*/dist/`
  — the old `apps/*/dist/` was one level too shallow and the workflow had
  no trunk step at all (2fc4915ce). This applies from the `v1.0.1` tag
  onward: `v1.0.0`'s payload predates the fix and ships no editor bundles
  (the finding is recorded in `release-checklist.md` §5; runtime proof
  pending the v1.0.1 tag run).
- **Release-Metadata — resolved**: the `release-metadata.yml` failure
  ("Checkout desktop-releases repo" → 404) is closed by creating the
  org-owned public repo `World-Office/desktop-releases` with an orphan
  `pages` branch (placeholder index.html — workflow-written; no desktop
  packaging exists yet). The workflow has no `workflow_dispatch`, so the
  supported trigger path was a re-run of the latest failed run:
  52638813725 green on 2026-12-30 [run] — "Checkout desktop-releases
  repo", "Generate releases.json" and "Commit and push" all succeeded, and
  `releases.json` (latest_version 1.0.0 + download/notes URLs) landed on
  `pages`.

## [1.0.0] - 2026-12-29

First stable release, cut at 3a70f1f26 after the census and the release track
(withdrawal, advisory containment, auth audit). Five editors ship: word
(ribbon-leptos), sheet, slide, diagram, pdf.

> **Note — the withdrawn earlier tag.** An earlier `v1.0.0` tag was cut
> 2026-12-06 against a830e9622 — 540 commits behind main at withdrawal — and
> carried stale claims that measurement disproved (a claimed 0-gap parity rig;
> "ODT as the standard format" while the lane's honest keep-rate was 15/94).
> That tag was withdrawn 2026-12-28 — deleted, not silently re-pointed — with
> the evidence in
> `docs/release-v1.0.0-withdrawal-2026-12-29.md`; the real 1.0.0 was cut
> 2026-12-29 at 3a70f1f26 after the census.

### Added

- **Five-editor Leptos/WASM suite** on the shared `wo-editor-shell` substrate
  (docclient, canvas pages, command bus, app frame): the `visio-leptos`
  reference diagram port (5341511de), copied for `sheet-leptos` (afcdc92e8),
  `presentation-leptos` (fd6996fe3) and `pdf-leptos` with pdf.js
  render/text/search end-to-end (de1db4c5f), plus the rebuilt word editor
  `ribbon-leptos` (38c7a6af1). `scripts/build-editor-wasm.sh` builds all five,
  and the deploy-freshness gate requires the wasm bundle so a stale build
  cannot ship.
- **ODT as the standard format — honestly this time**: `Doc::open` sniffs ODT
  bytes and routes them to the ODT parser (0be97ac82), the engine's canonical
  save is ODT and boots back (06d7481a4), DOCX remains the export
  alternative, and the direct `DocxBody <-> OdfDocument` bridge in `wo-x2t`
  routes the converters.
- **Conversion & document API**: the docserver split into domain modules
  (a1f152096) with `/api/conversion/convert`, `/api/documents`, page
  thumbnails on the document API + rail (2541bb18e), and save-form/WOPI
  endpoints.
- **AI assistance**: the plugins are real — translator, thesaurus, OCR and
  the vision route round-trip through `POST /ai/generate` (99c1fdaa6,
  34d53d2fb), with an honest not-wired fallback when no provider is
  configured.
- **Co-edit**: sheet cloud parity with the word editor — WOPI boot, co-edit,
  presence (ff9e9077d); browser-level e2e proves two WOPI boots converge
  through the coauthoring service (cf5c7b8d6).
- **Brotli serving**: builds emit `<name>.wasm.br` beside the staged `.gz`
  (338e848fa) and wo-docserver negotiates br > gzip > identity (9f4732397) —
  measured 27.1% of raw size, 29.7% fewer bytes than gzip.
- **The demo** (world-office.graphwiz.ai/demo/): side-by-side
  OnlyOffice-vs-ribbon-leptos with the census numbers, auto-open on load
  (61d83894e), a guided tour that names the editor each step drives
  (f84d6d978), shipped to production (cac94a9e7) — prod runs b9f09c018.
- **Deploy path safety**: dry-run, explicit flag and post-deploy verification
  (286b0aba3), plus a documented rollback path via the `~/editor-ui-latest`
  symlink flip (47bd6e688).

### Changed

- The ODT keep-rate campaign (X6): page geometry survives save/reboot
  (d8aee9771), run/paragraph formatting and the 19 styles rows survive the
  round-trip (d4bf4983a, e5a7261a3) — the lane's honest keep-rate rose from
  15/94 at the withdrawn tag to 57/94.
- The whole zip family migrated 2 → 9: both workspace pins and the server
  (f00d89ee9, d77c019a6), replacing the expiring-waiver approach with the
  durable fix.

### Fixed

- **The format matrix**: word's Download As now offers what always works
  first — ODT and DOCX as real client-side downloads produced by the engine
  serializers — and honestly refuses the conversion targets that need the
  docserver instead of offering downloads that cannot run standalone
  (ecf54fdbd).

### Removed

- The React editor stack: the frontend is Rust/Leptos compiled to wasm
  throughout (7f1fa4e71, ADR-F1).
- **word-dom**, the sixth (spike) editor: the app crate, the WD-BRIDGE
  adapter, its CI workflow, the docserver `/word-dom/` routes, the deploy
  staging pair + compose mount, and the demo/word-dom-deploy plumbing are
  gone (b9f09c018). The editor set is five. Its history is preserved in the
  census artifacts and the `archive/feat-ui-ribbon-rework` tag.

### Security

- **Advisory containment (X23-CONTAIN)**: serde_json, url, anyhow and rustix
  bumped to patched releases — `cargo audit` exits 0 again; the new
  `wo_common::bounded_json` gate (1 MiB cap + non-recursive depth pre-scan)
  rejects untrusted JSON before the parser runs, wired into the wasm bundle's
  `apply_op` boundary (1597dbc78, a3bf63b91); per-advisory dispositions with
  measured reachability in `docs/security-advisory-dispositions-2026-12.md`
  (ddef94673).
- **Auth/WOPI audit** (d1e064a99) with its gaps closed: `POST /ai/generate`
  brought under the auth gate (f29e9c33f), the WOPI token issuer added to
  Claims and enforced end to end (cbb39f1e2), `/hosting/wopi` recorded as
  deliberately public with its state-growth vector bounded (cd75feb91), and
  the unauthenticated arbitrary-file-read on `/dictionaries` closed with
  canonicalize + starts_with containment (48a412b06).

[Unreleased]: https://codeberg.org/World-Office/server/compare/v1.0.1...HEAD
[1.0.1]: https://codeberg.org/World-Office/server/compare/v1.0.0...v1.0.1
[1.0.0]: https://codeberg.org/World-Office/server/releases/tag/v1.0.0
[release]: https://github.com/World-Office/server/releases/tag/v1.0.0
[run]: https://github.com/World-Office/server/actions/runs/52638813725

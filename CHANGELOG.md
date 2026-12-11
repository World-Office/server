# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/) and the
project uses [Conventional Commits](https://www.conventionalcommits.org/).

## v1.0.0

First stable release of the World Office Leptos/WASM suite. This milestone
distills the 1,600+ conventional commits since v0.1.0 (865 `feat`, 382 `fix`)
into the highlights below.

### Added

- **Five-editor WASM suite**: `visio-leptos` reference port on the distilled
  `wo-editor-shell` substrate (docclient, canvas pages, command bus, app
  frame), copied for `sheet-leptos`, `presentation-leptos` and `pdf-leptos`
  (pdf.js render/text/search end-to-end), plus the rebuilt `ribbon-leptos`
  word editor — the React editor stack was removed entirely (ADR-F1).
- **Build & deploy**: `scripts/build-editor-wasm.sh` / `make-editor-ui.sh`
  build all five editors from the tree; the deploy-freshness gate requires
  the wasm bundle so a stale or React release can never ship.
- **ODT as the standard format**: `wo-odf` ODT open (`create_document`),
  canonical ODT save in the engine and docserver (File > Save stores ODT,
  DOCX is the alternative export), and the direct `DocxBody <-> OdfDocument`
  bridge in `wo-x2t` routing all converters.
- **Conversion & document API**: docserver split into domain modules with
  `/api/conversion/convert`, `/api/documents`, page thumbnails
  (`pages/{n}.png`), save-form and WOPI endpoints; `wo-x2t` converters split
  into per-format modules behind the same public API.
- **AI assistance**: `window.AI_BASE_URL` defaults to same-origin and the
  panel round-trips through `POST /ai/generate`, with an honest not-wired
  fallback when no provider is configured.
- **Parity conformance**: cross-editor parity rig at 0 command gaps across
  the five editors, with behavioral L2 probes (dialogs, keys, selection)
  consolidated in the census ledger.

### Fixed

- Command parity defects found by the shared probes (sheets: rename/find/
  replace/dataValidation dispatch; undo deep-restore BUG7 cohort; context
  sidebar and renderer-wasm regressions).
- Format fidelity: OOXML/wo-oxml round-trips, ODT image serialization and
  span formatting (strike/font/color), x2t converter edge cases.
- CI/deploy: stale Cargo.lock entries that would break `--locked` builds,
  deploy freshness wiring, and single-target test gates so probes survive
  `grep -q` pipelines.

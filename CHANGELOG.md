# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/) and the
project uses [Conventional Commits](https://www.conventionalcommits.org/).

## X23-CONTAIN — 2026-12-29 — contain the 5 Rust advisories

`cargo audit` exits **0**: 0 vulnerabilities, 1 allowed warning. The weekly
Security workflow's `error: 5 vulnerabilities found!` is closed. Full
per-advisory write-up with measured reachability:
`docs/security-advisory-dispositions-2026-12.md`.

### Fixed (eliminated — patched releases existed by 2026-12-29, contradicting the 12-28 "NO FIX YET" measurement)

- serde_json 1.0.149 -> 1.0.157: RUSTSEC-2026-0650, RUSTSEC-2026-0659,
  RUSTSEC-2026-0649.
- url 2.5.8 -> 2.5.9: RUSTSEC-2026-0592.
- anyhow 1.0.102 -> 1.0.105 (RUSTSEC-2026-0190), rustix 1.1.4 -> 1.1.7
  (RUSTSEC-2026-0486), pin-project-lite 0.2.17 -> 0.2.19 (yanked, un-yanked).

### Added (containment kept as defense-in-depth)

- `wo_common::bounded_json` (core/crates/wo-common/src/bounded_json.rs):
  1 MiB size cap + linear non-recursive depth pre-scan (127 levels, pinned
  to serde_json's measured default) reject untrusted JSON **before** the
  parser runs. Wired into the wasm bundle's untrusted boundary
  `apply_op` (core/crates/wo-renderer-wasm/src/lib.rs). 8 tests prove the
  gate (5 module + 3 on the exported boundary).

### Findings (measured, recorded — not silently dropped)

- **RUSTSEC-2026-0620 (curve25519-dalek) premise disproven**: the crate is
  no longer in the dependency graph at all — the oauth2 migration removed
  openidconnect from Cargo.lock (`cargo tree -i curve25519-dalek`:
  "did not match any packages"; `grep curve25519 Cargo.lock`: 0 hits). The
  advisory was resolved before this task; openidconnect must NOT be
  re-added. The task brief's "main.rs uses it 31x" is also stale:
  `grep -c openidconnect services/identity-service/src/main.rs` = 0; the
  `oidc` feature is an empty compatibility default.
- **secure-gate 0.9.0-rc.12 yanked and unsilenceable**: cargo-audit has no
  ignore mechanism for yanked crates (advisory IDs only) and no update path
  exists (`cargo update -p secure-gate --dry-run` and `cargo update -p
  msoffice-crypto --dry-run` both lock 0 packages — msoffice-crypto
  0.1.0-rc.5, itself unreplaced, pins it). It is a warning; the audit still
  exits 0. Revisit when msoffice-crypto publishes a release without it.
- Warning-class allow-with-reason entries recorded in `.cargo/audit.toml`:
  chrono (RUSTSEC-2026-0543), paste (RUSTSEC-2024-0436), rustybuzz
  (RUSTSEC-2026-0206), ttf-parser x2 (RUSTSEC-2026-0192).

## v1.0.0 — WITHDRAWN 2026-12-28 (do not install, do not trust)

> **This section describes a tag that no longer means what it claimed.** The
> `v1.0.0` tag (and the GitHub Release published against it on 2026-12-06)
> points at commit `a830e962` — **540 commits behind `main`**, dated 22 days
> BEFORE the completion block (X1–X11) began. Two of its headline claims were
> already false when measured against the merged HEAD:
>
> - *"Parity conformance: cross-editor parity rig at 0 command gaps across the
>   five editors"* — the X11 audit measures **TOTAL gaps = 4** (sheet 1,
>   presentation 2, visio 1; word and pdf 0), each gap named.
> - *"ODT as the standard format"* — the ODT lane's honest keep-rate was
>   **15/94** when the tag was cut; X6 raised it to **57/94** afterwards.
>
> The tag is being withdrawn (not silently re-pointed) and the release notes
> below are kept ONLY as the historical record of what was claimed. A real
> v1.0.0 requires the release track: **X22** (this correction), **X23** (close
> the 5 open Rust advisories — `cargo audit` currently reports
> `error: 5 vulnerabilities found!` and the weekly Security workflow has failed
> on 12-15, 12-21 and 12-28), **X24** (audit the 4,604-line auth/WOPI surface,
> which has 4 tests), then **X15** re-emits the audit. See
> `docs/superpowers/plans/2026-12-24-completion-roadmap.md`, "The release
> track".
>
> `Cargo.toml` says `version = "0.1.0"`, and that is the version this tree is.

### Historical notes (claimed 2026-12-06, unverified at that commit)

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

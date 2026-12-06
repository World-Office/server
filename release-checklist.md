# Release checklist — World Office v1.0.0

Command-exact steps to cut v1.0.0, per ROADMAP.md Phase 3:
`cargo test --workspace` → `pnpm typecheck` → tag → publish.
Doc-only commits keep the `[skip ci]` convention (that stays); the release
commit and the tag commit itself must NOT carry `[skip ci]`.

> **READ FIRST — the tag and the publish are HUMAN / maintainer-owned actions.**
> This document only *documents* them. No task, agent, or CI job may create
> the `v1.0.0` tag, push it, or publish artifacts. Everything below is the
> owner's runbook; the automated part begins only after the tag is pushed
> (`.github/workflows/release.yml` fires on `v*` tags).

Work from a clean checkout of the release branch (`leptos-port`):
`git status --porcelain` must be empty before any step below.

---

## 1. Test matrix (all green before anything else)

Root workspace crates (from the repo root; these four are workspace members
or standalone crates as noted):

- [ ] `cargo test -p wo-renderer-wasm` — wasm renderer (incl. the ODT arm).
- [ ] `cargo test -p wo-ooxml` — OOXML parser/serializer.
- [ ] `cargo test -p wo-ooxml-ops` — OOXML op layer.
- [ ] `cargo test -p wo-x2t` — x2t conversion core.
      NOTE: `core/crates/wo-x2t` is NOT a root-workspace member, so if the
      `-p` form cannot resolve it, run it standalone:
      `(cd core/crates/wo-x2t && cargo test)` (converter + per-format
      `converters/` suites).
- [ ] `cargo test --workspace` — the full root workspace sweep (docserver,
      wo-docserver lib, services, all `core/crates/*` members).
- [ ] `(cd apps/web/apps/ribbon-leptos && cargo test --lib)` — the word
      editor lib suite (the R2 anchor: green with 0 failed).
- [ ] `(cd apps/web/apps/sheet-leptos && cargo test)` — sheet editor.
- [ ] `(cd apps/web/apps/presentation-leptos && cargo test)` — slide editor.
- [ ] `(cd apps/web/apps/visio-leptos && cargo test)` — diagram editor.
- [ ] `(cd apps/web/apps/pdf-leptos && cargo test)` — pdf editor.
      (The 5 app crates are NOT root-workspace members — each has its own
      lockfile and trunk setup, so `cargo test --workspace` does NOT cover
      them; run each one, as above.)

5-app command-parity + done-gates (from the repo root; these drive a real
browser per editor, so budget time):

- [ ] `bash tests/parity/parity-report.sh` — must end `TOTAL gaps=0` across
      the 5 editors (word/sheet/slide/visio/pdf).
- [ ] `bash tests/parity/roadmap-finish-report.sh` — must end
      `FINISH gaps=0` (E1–E4, M1/M2, R1/R2 all PASS).
- [ ] `bash apps/web/apps/ribbon-leptos/gate/docroundtrip.sh` — word
      doc-roundtrip gate (open → edit → save → re-open parity).
      NOTE: the gate lives inside the app (`apps/web/apps/ribbon-leptos/gate/`);
      `tests/parity/gate/docroundtrip.sh` does not exist.

Wasm editor builds build clean (pre-warms the parity browser builds too):

- [ ] `bash scripts/build-editor-wasm.sh word /tmp/rel-check`
- [ ] `bash scripts/build-editor-wasm.sh sheet /tmp/rel-check`
- [ ] `bash scripts/build-editor-wasm.sh presentation /tmp/rel-check`
- [ ] `bash scripts/build-editor-wasm.sh visio /tmp/rel-check`
- [ ] `bash scripts/build-editor-wasm.sh pdf /tmp/rel-check`

## 2. Typecheck / build

- [ ] `pnpm install` (fresh lockfile install, reproducible CI parity).
- [ ] `pnpm typecheck` — runs `turbo run typecheck` across the monorepo
      (root `package.json`: `"typecheck": "turbo run typecheck"`).
- [ ] `cargo build --workspace --release` — release profile compiles clean,
      no warnings regression.
- [ ] `cargo build -p wo-docserver --release` — the docserver binary that
      ships to the server image builds.

Release-commit hygiene:

- [ ] `CHANGELOG.md` and `release-checklist.md` are committed on the release
      branch (doc-only commits may keep `[skip ci]`; the release commit must not).
- [ ] `git diff --stat` clean; `Cargo.lock` committed and `--locked` builds pass:
      `cargo build --workspace --release --locked`.

## 3. Tag — MANUAL, human/publish action (do NOT execute from a task)

Everything above is green? Then, and only then, the release owner cuts the tag.
**Creating the tag is a human/publish action — this checklist only documents
it; do not tag as part of any automated task or campaign (explicitly out of
scope per the roadmap directive).**

- [ ] HUMAN: confirm the branch tip is the reviewed release commit:
      `git log -1` on `leptos-port`.
- [ ] HUMAN: `git tag -a v1.0.0 -m "World Office v1.0.0" <release-commit>`
- [ ] HUMAN: `git push origin v1.0.0` — pushing the `v*` tag triggers
      `.github/workflows/release.yml` (jobs: `build-core` → Rust release
      artifacts, `build-web` → web app builds, `create-release` → GitHub
      Release with generated release notes) and `.github/workflows/release.yml`
      companion `release-metadata.yml` (pages ref / Codeberg Pages metadata).
- [ ] Watch the Actions run: both build jobs green, `create-release` published
      with the `CHANGELOG.md` notes attached.

## 4. Publish — MANUAL (desktop packages + deployment)

Tag-triggered CI produces the CI artifacts; the desktop packages and the
deployment push are maintainer-owned, out of campaign scope:

- [ ] HUMAN: build desktop packages from the tagged commit
      (`cargo build --release -p wo-docserver` + the packaging pipeline for
      `.deb` / AppImage) — no automated `.deb`/AppImage job exists in
      `release.yml` yet, so this is a local/packager step.
- [ ] HUMAN: smoke the packaged build (open a .docx, save as ODT, export PDF).
- [ ] HUMAN: publish/sign the `.deb` + AppImage to the download location and
      announce with the GitHub Release link.
- [ ] HUMAN: verify the deployed docserver reports version 1.0.0
      (`/api/version` or equivalent) and Codeberg Pages metadata refreshed.

---

Done when: sections 1–2 fully checked by CI/agents, sections 3–4 checked by
the release owner. Any red item stops the release — no partial cuts.

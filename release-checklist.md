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

## 5. Rollback — the way back (legion production)

A production deploy moves forward by flipping the `~/editor-ui-latest` symlink
to a new staged bundle and restarting the docserver so its ro bind mounts
re-read it (`scripts/deploy-legion.sh` steps 1 and 3). The rollback is that
same mechanism in reverse, automated by `scripts/rollback-legion.sh`:

- the flip is `ln -sfn editor-ui-<prev> /home/weiss/editor-ui-latest` — the
  path the compose file mounts literally, never a write-through;
- the restart is `docker compose -p opencloud-compose --project-directory
  /home/weiss/opencloud-compose -f .../docker-compose.yml restart docserver`
  (restart, NOT recreate: no image build, no compose edit, no new container);
- the proof is every staged editor's live `/​<app>/build-info.json` reporting
  the previous sha.

"Previous" comes from the deploy history file `~/.editor-ui-history` (a flip
log; `deploy-legion.sh` appends each deployed sha, the rollback appends each
sha it rolls to, so repeated rollbacks walk backwards one bundle per run).
The bundle dirs' mtimes order BUILDS (`cp -a` preserves them), not deploys —
they are shown by `--list` as candidates only, never guessed as the target.

- [ ] Dry-run first (mutates nothing — no symlink, no docker, no curl):
      `bash scripts/rollback-legion.sh --dry-run`
- [ ] See what is served now and which bundles are candidates:
      `bash scripts/rollback-legion.sh --list`
      (measured 2026-12-29 on legion: serving `editor-ui-fa1d3a44`, no
      history on record yet — the first post-fix deploy writes it; until then
      a live rollback refuses and needs `--to <sha>`)
- [ ] Roll back (real run — VPN/legion only, it restarts the docserver):
      `bash scripts/rollback-legion.sh` — or name the bundle when no history
      records it: `bash scripts/rollback-legion.sh --to <sha7>`
      A live run REFUSES (non-zero exit, no mutation) when there is nothing
      to roll back to: no history entry before the served sha and no `--to`.
      If the post-rollback verification fails, the script flips the symlink
      BACK to the bundle that was serving and restarts again, so a bad
      rollback leaves production where it was.
- [ ] Expected duration: the symlink flip is ~1 ms (measured 2026-12-29,
      `date +%s%N` around a real `ln -sfn` in a sandbox); the mechanism only
      (flip + restart + verify against stubbed docker/curl) ran end-to-end in
      37 ms (`bash scripts/rollback-legion.sh --test`, PROVEN output); the
      dominant cost is the docserver restart, which `scripts/deploy-legion.sh`
      records as a container that took ~10 s to come back. Budget under a
      minute plus the build-info poll (60 × 2 s worst case in the script).
- [ ] Verification step — the old bundle is SERVING again, not just linked:
      the script polls every staged editor (the set is derived from
      `tests/parity/make-editor-ui.sh`, so staging and verification cannot
      drift) until each reports the previous sha. Prove it independently:
      `curl -fsS http://192.168.42.42:8082/word/build-info.json` (and the
      other five: sheet, slide, diagram, pdf, word-dom) must show
      `"sha":"<previous-sha>"`, and `.../health` must answer `ok`.
- [ ] Mechanism proof without touching production:
      `bash scripts/rollback-legion.sh --test` — end-to-end sandbox self-test
      (stub docker + stub curl, throwaway bundles) proving the refusal when
      nothing precedes the served bundle, the exact flip, the exact
      `docker compose restart docserver` argv, the `--to` path, the
      missing-target refusal, and the auto-restore on a failed verification.
      Run 2026-12-29: all six PROVEN checks pass, exit 0, the live symlink
      (`editor-ui-fa1d3a44`) and all containers untouched.

No step here recreates a container, cuts a tag, or publishes anything.

---

Done when: sections 1–2 fully checked by CI/agents, sections 3–4 checked by
the release owner. Any red item stops the release — no partial cuts.

## 5. FINDINGS from the first v1.0.0 tag run (2026-12-29, recorded — never hidden)

- FINDING Release-Metadata: `.github/workflows/release-metadata.yml` fails at
  "Checkout desktop-releases repo" — the `World-Office/desktop-releases`
  repository (branch `pages`) does not exist (404 even authenticated). The
  workflow (written 2026-12-06) references infrastructure that was never
  created. Fix options: create the repo + pages branch, or retire the
  metadata workflow until desktop packaging exists.
  RESOLVED 2026-12-30 (create option taken; retirement stays noted here as
  the alternative): the org-owned public repo `World-Office/desktop-releases`
  was created (description "Release metadata pages for World-Office desktop
  packaging") with an orphan `pages` branch seeded by a placeholder
  `index.html` (honest one-liner: this branch is written by the
  release-metadata workflow; no desktop packaging exists yet). The workflow
  has NO workflow_dispatch (only the `v*` tag-push trigger), so the supported
  trigger path was `gh run rerun` on the latest failed run — run 52638813725
  re-ran GREEN on 2026-12-30: "Checkout desktop-releases repo",
  "Generate releases.json" and "Commit and push" all succeeded, and
  `releases.json` (latest_version 1.0.0 + download/notes URLs) landed on
  `pages`. Pending nothing — this one IS verifiable now. Extension
  2026-12-31: the metadata workflow regenerated for v1.0.1 (run 52927084525)
  but its download_url advertised a PHANTOM .deb asset (no desktop packaging
  exists). Fixed honestly (commit ef21f2b2e): the workflow advertises the
  .deb only if the release actually ships one, else links the release page;
  the live pages release.json was patched by hand the same day (workflow
  reruns use the tag's file — the fix lands on the next tag).
- FINDING Release-Create: the `Create GitHub Release` step fails with
  "Parameter token or opts.auth is required" — `GH_RELEASE_TOKEN` (repo
  secret, dated 2026-12-06) resolves EMPTY at runtime (proven by a length
  probe, run 52640814214). The build jobs themselves are GREEN (Build Web
  Apps, Build Rust Crates) — the artifacts exist, only the release object is
  blocked. Fix: the owner re-stores the secret with a PAT holding
  `contents: write` on this repo, then re-runs the failed jobs of
  run 52638813634 — no re-tag needed.
  RESOLVED 2026-12-30: the secret was re-stored (the org-admin gh CLI token,
  `repo` scope covers contents:write); the failed job re-ran GREEN; the
  release object was created with all 9 assets; a GitHub-side transient
  outage ("No server is currently available") killed the publish step and
  left the release a DRAFT — published manually (gh release edit
  --draft=false --latest). Live at
  https://github.com/World-Office/server/releases/tag/v1.0.0 (assets
  spot-checked: wo-docserver is a real ELF x86-64 binary; tarball intact).
  Release body CORRECTED same day: softprops had attached the new assets to
  the pre-existing WITHDRAWN release object, keeping its 2026-12-28
  withdrawal text — the body is now the honest [1.0.0] CHANGELOG section
  (the withdrawn-tag note kept as history) + a provenance/payload section
  (CI run, the asset list, the Release-Payload finding, the after-the-cut
  parity-zero note). Verified: no stale 0-gap claim anywhere in the body.
- FINDING Release-Payload (NEW, 2026-12-30, OPEN — recorded not hidden):
  the release's web payload has NEVER included the editor bundles. The
  `web-build` artifact globs `apps/*/dist/` (one level too shallow — the
  editors are at `apps/web/apps/*-leptos/dist/`), and release.yml has NO
  trunk step at all, so CI cannot build editor wasm regardless of the glob
  (the editors are NOT pnpm packages — no package.json; they build via
  scripts/build-editor-wasm.sh + trunk). The published v1.0.0 ships:
  wo-docserver ELF + packages/wopi-client/dist + CHANGELOG only. The
  editors ship live via the deploy pipeline (editor-ui trees,
  editor.cloud.graphwiz.ai — byte-verified at 83523849e), not via Releases.
  Fix for v1.0.1: add trunk install + per-editor
  scripts/build-editor-wasm.sh steps to the web job, and correct the
  artifact glob to `apps/web/apps/*/dist/`. (Also observed: the
  softprops metadata-update steps log non-fatal "Not Found" warnings on
  draft assets — cosmetic, do not fail the job for them.)
  LANDED 2026-12-30 (fix landed — release.yml trunk step + glob correction,
  commit 2fc4915ce): the web job installs trunk, runs
  `scripts/build-editor-wasm.sh` for all five editors (no `|| true` — a
  failed editor build fails the job) and the upload glob now carries
  `apps/web/apps/*/dist/`, so the next tag's release payload ships the
  editor bundles. v1.0.0's payload predates the fix and is not retrofitted.
  RESOLVED 2026-12-31 — runtime proof delivered by the v1.0.1 tag run
  (run 52927084572, both jobs green): the v1.0.1 release carries 58 assets
  including all five editors' `*_bg.wasm` plus `.br`/`.gz` variants, the
  docserver binary, pdf.js fonts and the ops CSS. The worker also folded
  the former create-release job into the web job (both artifacts still
  download; `needs: [build-core]`) and added brotli to the apt list —
  `build-editor-wasm.sh` refuses to run without it.

- FINDING Release-Changelog (NEW, 2026-12-31, RESOLVED same day): v1.0.0's
  `CHANGELOG.md` release asset was never the repo changelog — it was the
  withdrawn December-6 tag's changelog (2446 bytes, `apps/web/CHANGELOG.md`,
  conventional-commits era) that silently survived the withdrawal because
  softprops skips assets that already exist on the release object, and a
  dist-tree copy put a same-named file into the payload glob. v1.0.1 then
  shipped NO changelog asset. Fix (commit 316e64217): `files:` names the
  root `CHANGELOG.md` explicitly (gate (g) pins it — RED-proven), and both
  releases were patched in place: v1.0.0 now carries the true 8360-byte
  changelog as of that tag, v1.0.1 the stamped 1.0.1 one (8044 bytes).
  Lesson: verify release assets BY CONTENT, not by name.

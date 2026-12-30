# KNOWN ISSUES — World-Office server

Triage log for long-standing breakages that cannot be fixed from a single,
narrowly-scoped change (they need source edits in crates/apps/packages that
are owned by other work items). Each entry lists the **blocker** and the
**workaround** currently in effect.

Status snapshot: swept 2026-11-08 (L2O-05) over the 2026-09-14 baseline
(main @ `7a777d89`, where `ci.yml`, `wasm.yml` and `docker.yml` were red).
At that sweep every CI entry was verified **resolved** or **historical**; no
job or step in `ci.yml` carries `continue-on-error` anymore (re-checked
2026-12-29: still zero `continue-on-error` across every workflow in
`.github/workflows/`). `deploy.yml` was green throughout and is unaffected.

**Re-verified 2026-12-29 at HEAD `3a70f1f26`** (the v1.0.0 tag cut): every
entry below was re-checked against the code it names at that commit. Entries
that still hold carry an `as-of 2026-12-29 @ 3a70f1f26` stamp line; entries
whose premise is gone are CLOSED 2026-12-29 with the reason stated on the
closure line, and stay in this file for history (exactly like the census
artifacts keep theirs). Two structural facts changed the ground truth since
the 2026-11-08 sweep: the React editors were removed 2026-11-27 (ADR-F1 —
which closed entry 7's docker `build-frontend` half), and the editor set is
FIVE (word = ribbon-leptos, sheet, slide, diagram, pdf). Four long-standing
parity gaps remain OPEN by owner decision and are now tracked here as
entries 8–11; each names its blocker and the honest-refusal workaround in
effect.

The general policy for workflow gates: jobs that fail only because of an
issue listed here carry `continue-on-error: true` plus a `KNOWN-ISSUES`
comment so the workflow stays green while the underlying fix lands in a
dedicated change. When the root cause is fixed, remove the
`continue-on-error` and the comment.

---

## 1. wo-x2t-wasm cross-compiles `uuid` without a wasm RNG feature ✅ resolved 2026-11-08

**Was affected:** `wasm.yml` → job `Build wo-x2t-wasm` (exit 101).

**Symptom (CI log, at the time):**
```
error: to use `uuid` on `wasm32-unknown-unknown`, specify a source of
randomness using one of the `js`, `rng-getrandom`, or `rng-rand` features
  --> uuid-1.23.1/src/rng.rs:104:5
error: could not compile `uuid` (lib) due to 1 previous error
```

**Resolution (verified 2026-11-08):** the fix landed in three layers and
both workspace resolutions are green now.

- Root workspace: `Cargo.toml` pins `uuid = { version = "1", features =
  ["v4", "js"] }` and `.cargo/config.toml` selects the getrandom 0.4
  `wasm_js` backend for `wasm32-unknown-unknown` (getrandom 0.4 arrives via
  msoffice-crypto → rand 0.10); `wo-x2t-wasm` additionally declares the
  wasm32-target `getrandom` dep itself.
- Nested workspace: `wasm-pack` (used by the pnpm build scripts) resolves
  from `core/`, whose `uuid` spec (`v4, serde`, no `js`) still reproduced
  the exact compile_error above with uuid 1.23.4 (verified red before this
  change). `core/Cargo.toml` is now synced to
  `uuid = { version = "1", features = ["v4", "serde", "js"] }` per its own
  keep-in-sync mandate (wo-docserver is a member of both workspaces).
- Verified: `cargo build --target wasm32-unknown-unknown -p wo-x2t-wasm`
  exits 0 from **both** the repo root and `core/`.

While re-verifying, the job's test step turned out to be a no-op:
`wasm-pack test --node -p wo-x2t-wasm` was invoked at the workspace root,
where wasm-pack dies with `failed to parse manifest … missing field
'package'` before running a single test — masked by `continue-on-error`.
The step now runs `wasm-pack test --node` with
`working-directory: core/crates/wo-x2t-wasm` (verified exit 0) and is
required again, so the job cannot silently regress.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD: root `Cargo.toml` still
pins `uuid = { version = "1", features = ["v4", "js"] }`;
`.cargo/config.toml` still selects the getrandom `wasm_js` backend for
`wasm32-unknown-unknown`; `core/Cargo.toml` still carries
`["v4", "serde", "js"]`; `wasm.yml` still runs the test step with
`working-directory: core/crates/wo-x2t-wasm`; and no workflow in
`.github/workflows/` carries `continue-on-error` anymore.

---

## 2. pdfium guard in wo-pdf-render tests (HISTORICAL — resolved 2026-11-08 in L2O-04)

**Was affected:** `ci.yml` → job `coverage-rust` (`cargo llvm-cov --workspace
--lib`, exit 101 → job red, kept green via `continue-on-error`).

**Symptom (CI log, at the time):**
```
thread 'annotation::tests::test_parse_annotations_none' panicked at
  core/crates/wo-pdf-render/src/annotation.rs:156:45:
Pdfium not available for tests: "pdfium initialization failed:
LoadLibraryError(DlOpen { desc: \"libpdfium.so: cannot open shared object
file: No such file or directory\" ..."
...
test result: FAILED. 19 passed; 5 failed; 7 ignored
```

**Root cause (fixed):** `wo-pdf-render/build.rs` auto-downloads and caches
`libpdfium.so` under `$CARGO_HOME/pdfium-vendored/<ver>/linux-x86_64/` and
emits `cargo:rustc-env=WO_PDF_RENDER_LIB_PATH`, but nothing added that
directory to the runtime library path (`LD_LIBRARY_PATH`), so initializing
the Pdfium backend failed to `dlopen` the library.

**Fix (in effect):** `PdfiumBackend::new()` now binds to the build-time
vendored library path (absolute path, no `LD_LIBRARY_PATH` needed) with the
platform loader path as fallback, and every pdfium-backed test goes through
the `crate::test_backend_or_skip()` runtime guard, which shares one
process-global backend (pdfium allows only one binding per process and is
not thread-safe — the guard serializes pdfium-backed tests) and skips its
assertions, with a logged reason, when the pdfium runtime is unavailable.
The previously `#[ignore]`d renderer/acroform tests were un-ignored behind
the same guard. `coverage-rust` had its `continue-on-error` removed and is
required again.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD: `PdfiumBackend` still
binds the build-time `WO_PDF_RENDER_LIB_PATH` vendored library path with the
platform loader as fallback
(`core/crates/wo-pdf-render/src/renderer.rs`), and the shared
`crate::test_backend_or_skip()` guard still serializes/skips pdfium-backed
tests (`core/crates/wo-pdf-render/src/lib.rs`). `coverage-rust` is still a
required `ci.yml` job.

---

## 3. ocis SSE TypeError in the collaboration stream (HISTORICAL — python docserver removed 2026-10-14; verified gone 2026-11-08)

**Was affected:** E2E / live integration with OpenCloud (OCIS). Never a
pinned CI gate.

**Symptom (at the time):** the editor's real-time collaboration push channel
was Server-Sent Events served by the Python docserver at
`GET /api/documents/{doc_id}/collab/stream`
(`opencloud-docserver/src/editor/router.py`, `media_type="text/event-stream"`,
seed `state` event then `ops`/`presence`/`resync` events with a
`: keepalive` heartbeat). Consumed **through the OCIS reverse proxy**,
browsers reported a `TypeError` (EventSource `event.data` handling /
proxy-buffered or re-chunked frames), so live coauth presence silently died
while the document itself kept working through the HTTP sync endpoints.

**Status (verified 2026-11-08):** the affected code no longer exists in this
tree — `opencloud-docserver` was removed on 2026-10-14 and the collab SSE
stream now lives in the Rust docserver
(`core/crates/wo-docserver/src/api_ext.rs::collab_stream`, routed at
`/api/documents/{id}/collab/stream` in `lib.rs`). The historical workaround
(sync endpoints `/api/documents/{id}/collab/text`, `sync`, `resync`) is
still the convergence path. Any proxy-framing defect against the Rust
endpoint would be a **new** issue, not this one; kept for history only.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD: `opencloud-docserver`
is still absent from the tree and the Rust docserver still owns the stream
(`core/crates/wo-docserver/src/api_ext.rs::collab_stream`, routed at
`/api/documents/{id}/collab/stream` in `src/lib.rs`). Stays historical —
the sync-endpoint workaround remains the convergence path.

---

## 4. rustfmt / clippy debt  ✅ resolved 2026-11-08

**Was:** `ci.yml` → job `lint-rust` (step `Check formatting` =
`cargo fmt --all -- --check` red; `Clippy -D warnings` would also be red)
on rustfmt debt in:
`core/crates/wo-docserver/src/wopi.rs`,
`core/crates/wo-renderer/src/fonts.rs`,
`core/crates/wo-renderer-wasm/src/lib.rs` (+ unit tests) and
`services/coauthoring-service/src/main.rs`.

**Resolution:** the owning source changes landed and the gate is green again
— `cargo fmt --all -- --check` and
`cargo clippy --workspace --all-targets -- -D warnings` both exit 0 on the
repo root (verified on nightly, rustfmt 1.12.0-nightly / rustc
1.101.0-nightly). `lint-rust` no longer sets `continue-on-error`, so the job
is a required gate once more.

Note for future triage: `wo-docserver`, `wo-renderer` and
`wo-renderer-wasm` pin `edition = "2021"` in their manifests, so `cargo fmt`
formats them with the 2021 *style* edition. Running
`rustfmt --edition 2024 --check` on those files still shows a diff
(import ordering, `assert!` wrapping) — that is style-edition drift, not gate
debt; it only goes away if those crates migrate to edition 2024.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD: `cargo fmt --all --
--check` exits 0 from the repo root, `lint-rust` is still a required
`ci.yml` job with no `continue-on-error`, and the edition-2021 style-drift
note above still applies (clippy itself was not re-run in this offline pass;
the last recorded full-green run is CI 52382879184, all nine `ci.yml` jobs).

---

## 5. wo-ooxml: test_roundtrip_with_formatting fails on missing underline XML ✅ resolved (verified 2026-11-08)

**Was affected:** `ci.yml` → job `test-rust-unit`
(`cargo test -p wo-ooxml --lib`, exit 101).

**Symptom (CI log, at the time):**  
`assertion failed: doc_content.contains("<w:u w:val=\"single\"/>")` in  
`roundtrip::tests::test_roundtrip_with_formatting` (file  
`core/crates/wo-ooxml/src/roundtrip.rs`).

The round-trip test created a docx with underlined text and expected the
`w:u` element to survive parse → serialize; the serializer dropped it.

**Resolution (verified 2026-11-08):** underline emission landed in
`wo-ooxml`. The test runs un-`#[ignore]`d and passes —
`cargo test -p wo-ooxml --lib` → 66 passed / 0 failed / 0 ignored
(the `roundtrip` filter alone: 11 passed, including
`test_roundtrip_with_formatting`). Neither workaround from the original
entry was ever needed on the current tree: the test is not ignored and
`test-rust-unit` carries no `continue-on-error`.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD:
`cargo test -p wo-ooxml --lib roundtrip` → 23 passed / 0 failed / 0 ignored
(the filter has grown from 11 to 23 tests since 2026-11-08;
`test_roundtrip_with_formatting` among them, still un-ignored),
and `test-rust-unit` still carries no `continue-on-error`.

---

## 6. Biome format debt — packages/wopi-client  ✅ resolved 2026-10-05, re-verified 2026-11-08

**Was:** `ci.yml` → job `lint-ts` (`pnpm lint`, red) from a Biome format diff
in `packages/wopi-client`.

**Resolution:** ran `biome check --write` across the six red workspaces
(`wopi-client`, `editor-common`, `pdfeditor`, `presentationeditor`,
`spreadsheeteditor`, `visioeditor`) — safe format/organizeImports fixes only.
`lint-ts` no longer sets `continue-on-error`. Re-verified during the
2026-11-08 sweep: fresh `pnpm install --frozen-lockfile` +
`pnpm lint` → turbo **27/27 successful, exit 0**, zero Biome diffs.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD: the six workspaces
named above are still in the tree, `lint-ts` is still a required `ci.yml`
job with no `continue-on-error`, and the Biome config is unchanged in
substance. (The fresh-install `pnpm lint` re-run was not repeated in this
offline pass; the last recorded full-green run is CI 52382879184, all nine
`ci.yml` jobs including `lint-ts`.)
---

## 7. docker.yml: wasm-pack missing + GHCR org-package permission ✅ resolved (fixes landed 2026-10-13; verified 2026-11-08; build-frontend half CLOSED 2026-12-29 — premise gone)

**Was affected:** `.github/workflows/docker.yml` — `build-frontend` red with
`sh: 1: wasm-pack: not found` (the job never installed wasm-pack, unlike
`deploy.yml`), and `build-services` red with
`#26 ERROR: denied: installation not allowed to Create organization
package` (`secrets.GITHUB_TOKEN` lacked `write:packages` for the
`world-office` org namespace).

**Resolution (verified in-tree 2026-11-08):** both documented fixes are in
`docker.yml` — `taiki-e/install-action@wasm-pack` before the frontend build
(same as `ci.yml`/`deploy.yml`), and a workflow-level
`permissions: { contents: read, packages: write }` so the default
`GITHUB_TOKEN` login can create org packages. Deployment continues to be
served by `deploy.yml` (green).

CLOSED 2026-12-29 (the `build-frontend` half) — premise gone: the React
editors were removed 2026-11-27 (ADR-F1) and `docker.yml` no longer builds a
frontend image at all — it now builds the six service images only
(`build-services` matrix), and the docserver image is built on legion by
`build-docserver-image.yml` from the live editor-ui mount. There is no
frontend docker build left to miss a `wasm-pack` install. The GHCR half of
the fix is alive at HEAD and keeps its as-of stamp below.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD (GHCR half): `docker.yml`
still sets `permissions: { contents: read, packages: write }` with the
org-package denial quoted in its header comment.

---

## Open parity gaps (entries 8–11) — the four named gaps, OPEN by owner decision

The parity sweep (`tests/parity/parity-report.sh`, five editors) ends at
`TOTAL gaps=4` — exactly the four entries below: `insertTable` (sheet),
`formatPainter` + `insertIcons` (presentation), `toggleEditorMode` (visio).
Each needs a PRODUCT decision (build the object model? add a modal command
lane? ship a licensed catalog? port a code-editor surface?), not a coding
task, so they were deferred to the owner (2026-12-24 completion roadmap,
residual track) rather than quietly stubbed. The workaround contract is the
same for all four: the control renders at its spec tab per the ribbon
contract, the click answers with a refusal that NAMES the missing plane, and
the document/engine is left untouched (probe-asserted) — a silent stub would
be a defect, never a pass.

---

## 8. sheet `insertTable` — no worksheet-table object layer (OPEN — parity gap)

**Affected:** the sheet editor (`sheet-leptos`), Insert tab → Tables →
`cmd-insert-table` / `insertTable`. Counted in the sweep's `TOTAL gaps=4`
(`apps/web/apps/sheet-leptos/gate/effect-results.json`,
`Insert:cmd-insert-table` → verdict `gap`).

**Blocker:** the `wo-sheet` model has no table object yet, so the command has
nothing to write. `apps/web/apps/sheet-leptos/src/ops.rs` (`INSERT_OWNED` +
`insert_exec`) answers the honest refusal: "not wired yet — the
worksheet-table object layer (the wo-sheet model has no table object yet) is
an unwired plane in this app".

**Workaround in effect:** the honest refusal — the button renders at its spec
tab, the probe drives it with a real data block armed and asserts the
refusal names the unwired plane with the engine untouched (revision
unchanged). Table-like needs are served by cell-range formatting and the
wired chart/sparkline inserts.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD: the refusal is still
wired in `src/ops.rs` (`insertTable` → "the worksheet-table object layer"),
the bar row still exists (`BarSpecRow … id: "insert-table"`), and the gate
still records the `gap` verdict.

---

## 9. presentation `formatPainter` — no source-then-target paint mode (OPEN — parity gap)

**Affected:** the slide editor (`presentation-leptos`), Home tab →
`cmd-format-painter`. Counted in the sweep's `TOTAL gaps=4`
(`apps/web/apps/presentation-leptos/gate/effect-results.json`,
`Home:cmd-format-painter` → verdict `gap`).

**Blocker:** a format paint needs a source-then-target two-click mode, and
the one-shot bar dispatch has no lane for a modal command.
`apps/web/apps/presentation-leptos/src/ops.rs` answers
`FORMAT_PAINTER_REFUSAL`: "formatPainter — a paint needs a source, then a
target click — the one-shot bar dispatch has no lane for a two-click mode".

**Workaround in effect:** the honest refusal — `gate/effects.cjs` asserts the
refusal text and an untouched deck (probe set-up inserts a textbox first).
Users copy formatting manually (duplicate the source shape and restyle the
copy, or undo/redo around a restyle).

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD: `FORMAT_PAINTER_REFUSAL`
is still wired (`src/ops.rs`, `"formatPainter" => Some(Err(…))`) and the
gate still records the `gap` verdict.

---

## 10. presentation `insertIcons` — no local icon catalog (OPEN — parity gap)

**Affected:** the slide editor (`presentation-leptos`), Insert tab →
Illustrations → `cmd-insert-icons` / `insertIcon`. Counted in the sweep's
`TOTAL gaps=4` (`effect-results.json`, `Insert:cmd-insert-icons` → verdict
`gap`).

**Blocker:** the icon library is a stocked external-service catalog; this
editor has no local copy of one, so there is nothing to insert.
`apps/web/apps/presentation-leptos/src/ops.rs` answers the honest refusal:
"insertIcon — the icon library is an external service plane (a stocked icon
catalog); this editor has no local catalog to serve it from". Shipping one
means vendoring/licensing an icon set — a product decision.

**Workaround in effect:** the honest refusal, asserted by `gate/effects.cjs`
(the probe checks the refusal and an untouched empty slide). Local pictures
and shapes remain insertable for illustration needs.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD: the refusal is still
wired (`src/ops.rs`, `"insertIcon" => Some(Err(…))`; bar row `id:
"insert-icons"`), and the gate still records the `gap` verdict.

---

## 11. visio `toggleEditorMode` — no flowchart code-editor surface (OPEN — parity gap)

**Affected:** the diagram editor (`visio-leptos`), the React app's
editor-mode toggle (it revealed a Monaco-based code editor over the
flowchart). Counted in the sweep's `TOTAL gaps=4`
(`apps/web/apps/visio-leptos/gate/effect-results.json`,
`View:cmd-toggle-editor-mode` → verdict `gap`).

**Blocker:** this port has no flowchart code-editor surface to toggle — the
canvas diagram editor is the only mode here, and no mode plane exists to
flip. The control is deliberately not on the ribbon bar (`visio-leptos/README.md`:
a control for a nonexistent mode was dropped, not kept as a permanent
button), but the command stays dispatchable and refuses honestly. Closing
the gap means porting (or binding) a code-editor surface over the diagram
model — a product decision (the port has no flowchart engine behind it).

**Workaround in effect:** the honest refusal — the click answers
"toggleEditorMode — editor mode — this port has no flowchart code-editor
surface to toggle (the React app's editor mode reveals a Monaco-based code
editor over the flowchart; the canvas diagram editor is the only mode here)",
and the engine is untouched; `gate/effects.cjs` asserts exactly that string.

as-of 2026-12-29 @ 3a70f1f26 — re-verified at HEAD: the command is still in
`src/ops.rs` and the gate still records the `gap` verdict; the README still
documents the dropped control.

---

## How to clear these (cheat sheet)

Sweep state 2026-11-08 (L2O-05), re-swept 2026-12-29 @ `3a70f1f26`: the
seven CI rows below stay resolved or historical; the four parity rows at the
bottom are OPEN (they are the sweep's `TOTAL gaps=4`). No
`continue-on-error` remains anywhere in `ci.yml` (the two `wasm.yml` flags
are gone as well).

| Job (workflow) | Issue | Status | Fix landed in |
|---|---|---|---|
| `Build wo-x2t-wasm` (wasm.yml) | #1 uuid wasm RNG | ✅ resolved 2026-11-08 | `Cargo.toml` + `core/Cargo.toml` (uuid `js`) + wasm.yml test-step cwd |
| `coverage-rust` (ci.yml) | #2 pdfium guard | ✅ resolved 2026-11-08 (L2O-04) | `wo-pdf-render` vendored-lib binding + skip guard |
| E2E/live (not a gate) | #3 ocis SSE TypeError | historical — python docserver removed 2026-10-14 | n/a (Rust `wo-docserver` owns the stream now) |
| `lint-rust` (ci.yml) | #4 fmt/clippy debt | ✅ resolved 2026-11-08 | source fmt/clippy fixes (owning changes) |
| `test-rust-unit` (ci.yml) | #5 wo-ooxml underline roundtrip | ✅ resolved (test passes un-ignored) | `wo-ooxml` underline emission |
| `lint-ts` (ci.yml) | #6 wopi-client Biome | ✅ resolved 2026-10-05, re-verified 2026-11-08 | `biome check --write` across six workspaces |
| `build-frontend`/`build-services` (docker.yml) | #7 wasm-pack + GHCR permission | ✅ resolved 2026-10-13; build-frontend half CLOSED 2026-12-29 (job gone, ADR-F1) | `docker.yml`: wasm-pack install + `packages: write`; frontend docker build removed with the React editors |
| `sheet` editor parity (sweep, not a CI gate) | #8 sheet `insertTable` | **OPEN** — parity gap, honest refusal | owner-blocked: needs the `wo-sheet` worksheet-table object layer |
| `slide` editor parity (sweep, not a CI gate) | #9 presentation `formatPainter` | **OPEN** — parity gap, honest refusal | owner-blocked: needs a modal source-then-target command lane |
| `slide` editor parity (sweep, not a CI gate) | #10 presentation `insertIcons` | **OPEN** — parity gap, honest refusal | owner-blocked: needs a vendored/licensed icon catalog |
| `diagram` editor parity (sweep, not a CI gate) | #11 visio `toggleEditorMode` | **OPEN** — parity gap, honest refusal | owner-blocked: needs a flowchart code-editor surface |

---

## Professionalization audit — 2026-12-29

Terminal sweep of the `wo-professionalize` campaign (PRO-README, PRO-AGENTS,
PRO-CHANGELOG, PRO-CARGO, PRO-ISSUES), run in one pass over the whole repo at
HEAD `83049ee3346200f3befacec5f699a19c3394324a` (branch `tf/PRO-AUDIT`; this
verdict section lands as the next commit on that branch and merges to main).
The `cargo` legs cover the **server workspace** (root `Cargo.toml`); the five
editor apps are standalone workspaces (`core/crates/wo-editor-shell` and the
`apps/web/apps/*` crates are `exclude`d by name), which is exactly what keeps
`cargo build --workspace` resolvable — see finding N3 for the boundary.

**Sweep results:**

1. `cargo fmt --all -- --check` — **clean** (exit 0, zero diffs).
2. `cargo clippy --workspace --all-targets` — **0 errors, 0 lint warnings**
   (`grep -c '^error'` = 0; the only `warning:`-prefixed stderr lines are
   finding N1, which are not lints).
3. `cargo build --workspace` — **exit 0; 0 manifest warnings** (zero
   `unused dependency` and zero `manifest.*generated` lines — PRO-CARGO's
   "workspace-inherited metadata everywhere" claim holds).
4. Docs floors — **hold**: `README.md` has **0** `word-dom` matches;
   `AGENTS.md` has exactly **1** match, the single retirement note
   ("RETIRED 2026-12-29 (owner directive)"); `CHANGELOG.md` carries
   Keep-a-Changelog headings only at top level (`# Changelog`,
   `## [Unreleased]`, `## [1.0.0] - 2026-12-29`, plus `###` type sections —
   no stray top-level headings).

**Named findings** (recorded per the no-skip rule; all outside this task's
edit scope — README.md, AGENTS.md, CHANGELOG.md, docs/KNOWN-ISSUES.md — so
they are recorded here, not silently left):

- **N1 — `wo-pdf-render` build-script stderr lines.** The only
  `warning:`-prefixed lines in the clippy/build logs come from that crate's
  vendored-pdfium bootstrap script ("downloading pdfium-linux-x64.tgz
  (chromium/7881)…", "cached libpdfium.so at …"; the later build logged
  "cache hit — libpdfium.so for linux/x86_64"). These are cargo build-script
  progress messages, not rustc/clippy lints, and are expected where the
  vendored pdfium is fetched once into the offline cache. Not a gate risk;
  left as-is.
- **N2 — duplicate entries in root `Cargo.toml` `workspace.members`.** Five
  members are listed twice (`wo-wopi`, `wo-webdav`, `wo-docserver`,
  `wo-x2t-wasm`, `wo-renderer-wasm`). Cargo resolves the workspace fine and
  silently dedupes — no warning is emitted (which is why the leg-3 check
  stays at zero) — so this is cosmetic manifest debt, not breakage. Fixing it
  means editing root `Cargo.toml`, outside this task's file scope; recorded
  for a future manifest-hygiene change.
- **N3 — sweep boundary: the standalone editor workspaces are not swept by
  the repo-root `--workspace` legs.** `cargo fmt/clippy/build --workspace`
  from the repo root covers the 42 server-workspace members only; the five
  editor apps (ribbon-leptos, sheet-leptos, presentation-leptos, visio-leptos,
  pdf-leptos) build in their own workspaces against the excluded
  `wo-editor-shell` substrate. The ribbon-leptos lib's pre-existing clippy
  warnings (~18, per the campaign's own task records) are therefore
  **inherited, not re-measured**, by this sweep; sweeping the editor
  workspaces is a separate, wasm-target job that stays outside this audit.

**Verdict:** all four sweep gates green in one committed run; the five
campaign tasks' claims hold together as stated, and the open items above are
named rather than skipped. The four parity gaps (#8–#11) remain OPEN by
owner decision and are unchanged by this audit.

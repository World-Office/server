# X17-LINTS — the mechanical clippy fixes: triage record + the guard

Date: 2026-12-28 · base: 30112f0db · branch: tf/X17-LINTS

X16-AUDIT triaged the 33 clippy warnings FIX / ACCEPT / DEFER. This task owns
the FIX class only: `redundant_closure`, `unnecessary_map_or`,
`question_mark` / `needless_question_mark`, `unnecessary trailing semicolon`
(plus the `cargo fmt --all` half of the debt). The ACCEPT and DEFER classes are
RECORDED here, not silently fixed.

## The FIX class — already landed, verified still landed

The mechanical class landed 2026-12-28 at 7403faa62 (`style: cargo fmt --all`,
`style: clippy clean under CI's -D warnings`, `style: get_mut(0) ->
first_mut()`). This task GUARDS that landing instead of redoing it. Measured at
this base:

```
$ cargo clippy --workspace --all-targets 2>&1 | grep -cE '^warning: '
1                      # (a manifest notice — see "what remains"; the FIX class counts 0)
$ cargo clippy --workspace --all-targets -- -D warnings 2>&1 | grep -cE '^error'
0
$ cargo fmt --all --check && echo clean
clean
```

Zero `redundant_closure`, zero `unnecessary_map_or`, zero
`question_mark`/`needless_question_mark`, zero `unnecessary trailing
semicolon` remain anywhere in the workspace. Floor: <= 20 warnings from 33 —
measured 1 (a cargo-side unused-manifest-dep notice, not a clippy lint; see
below). Floor satisfied with margin.

## One guard fix this task had to land

`cargo fmt --all --check` was **red at base 30112f0db**: the
`wopi_tests.rs` precompressed-payload tests added by X17-COMPRESS were
formatted by the then-current nightly rustfmt; the freshly-installed
nightly-2026-12-27 rustfmt (1.103.0) rewraps the 14-byte hex rows and four
long `oneshot`/`to_bytes`/`client_accepts_gzip` lines. `cargo fmt --all`
(idempotent, no semantic change) brought the check back to green — 40/17
lines, one file. A red fmt at base is a regression to fix, never to inherit.

## What remains (measured, recorded — not fixed here)

1. **`warning: unused dependency tokio` — services-enterprise/webhook-service
   (the workspace's only remaining warning).** Class: unused-manifest-dep
   (X17-DEPS's class, not the lint class). RECORDED as a suspected
   `cargo::unused_dependencies` false positive, do NOT remove: the crate's own
   src names tokio five-plus times — `use tokio::sync::Mutex` in BOTH
   `src/lib.rs:23` and `src/main.rs:10`, `#[tokio::main]` (a proc-macro
   attribute, which cargo's detector is known to miss),
   `tokio::spawn`, `tokio::time::interval`, `tokio::net::TcpListener::bind`.
   Removing the dep breaks the build. Follow-up belongs to X17-DEPS's ledger,
   not the lint class.

2. **identity-service `openidconnect` — the roadmap's guard note is OBE on
   this tree, by a measured removal that already landed.** The note says
   "must NOT remove identity-service's optional openidconnect (a clippy false
   positive; main.rs uses the oidc feature 31x)". Measured at this base:
   `grep -rn openidconnect services/identity-service/src/` → **0 hits** — the
   `#[cfg(feature = "oidc")]` module in main.rs is oauth2-only since the
   oauth2 migration, and sibling task X17-DEPS already removed the dep on main
   (4440e3d39), quoting exactly this disagreement and turning the feature into
   a plain gate (`oidc = []`). Re-adding the dep would REGRESS clippy `-D
   warnings` (unused-dep error under CI's lint job). The stale 31x folklore is
   recorded here per the no-skip rule — the measurement (0 hits) wins, the
   same way X16's wasm-opt "30%" folklore lost to a measured 1.9%.

## ACCEPT / DEFER triage (recorded, not silently fixed)

The X16 triage split the original 33 warnings three ways. As of this base the
FIX leg is fully landed, so the remaining population is what the ACCEPT/DEFER
legs deliberately kept, plus one new notice:

- ACCEPT (kept deliberately, with the lint already satisfied or justified in
  place): the `#[allow(clippy::too_many_arguments)]` on
  `place_inline_images` (justified at f756c9c85), the get_first class CI's
  newer clippy catches (fixed at 7403faa62, now part of the landed guard),
  and the fmt debt itself (paid at d259c1f39, re-guarded by this task after
  the X17-COMPRESS drift).
- DEFER (not mechanical, out of this task's class, each with its own
  roadmap task): the 13 unused dependencies → X17-DEPS (landed, 9 of 10
  remaining crate-level notices removed; the 10th is the webhook-service
  `tokio` notice above), the openidconnect question → resolved by measurement
  on main (4440e3d39), `wo-editor-shell::canvas::paint` tuning → X17's
  profiling task, wasm-opt → REJECTED on evidence (1.9% measured vs the 30%
  claim), brotli serving → X19.

## Gate

```
cargo fmt --all --check                                  → clean
cargo clippy --workspace --all-targets -- -D warnings    → 0 errors
cargo test --workspace --lib                             → green (see commit)
```

# Security advisory dispositions — 2026-12-29 (task X23-CONTAIN)

Disposition for the five advisories the weekly Security workflow failed on
(2026-12-15, 2026-12-21, 2026-12-28: `error: 5 vulnerabilities found!`).
Measured with `cargo audit --json` at task start, `cargo tree -i <crate>@<ver>`
at the repo root, and `grep` of `Cargo.lock`. Every number below quotes a
command run in this worktree or a file it read.

**Status after this task: `cargo audit` exits 0** — 0 vulnerabilities,
1 allowed warning (yanked `secure-gate`, no advisory ID exists to ignore —
see below). The dispositions were applied on 2026-12-29; the advisory
database moved since the 2026-12-28 measurement: **patched upstream releases
now exist for all four still-reported advisories**, so the containment task
became an elimination task where possible.

## The premise that moved (recorded finding)

The task brief measured "NO FIX YET on all five" on 2026-12-28. On
2026-12-29 `cargo audit` reported solutions ("Upgrade to >=1.0.156 /
>=1.0.157 / >=2.5.9") and four of the five advisories were eliminated by
lockfile bump — containment is still kept in code for the wasm boundary as
defense-in-depth (see serde_json below). Two further premise changes:

- **RUSTSEC-2026-0620 (curve25519-dalek 5.0.0) is no longer in the
  dependency graph at all.** The brief's chain (ed25519-dalek 3.0.0 ->
  openidconnect 4.1.0 -> identity-service) was severed by the oauth2
  migration: `grep openidconnect Cargo.lock` = 0 hits,
  `grep curve25519 Cargo.lock` = 0 hits,
  `cargo tree -i curve25519-dalek` = `error: package ID specification
  'curve25519-dalek' did not match any packages`, and
  `grep -c openidconnect services/identity-service/src/main.rs` = 0 (the
  `#[cfg(feature = "oidc")]` module is oauth2-only per the Cargo.toml
  comment at services/identity-service/Cargo.toml:49-55). The advisory was
  already resolved before this task started; the `oidc` feature is kept as
  an (empty) default feature for compatibility and **openidconnect must not
  be re-added**.

## Per-advisory dispositions

### RUSTSEC-2026-0650 — serde_json: `Value` from untrusted input can overflow stack

- **Was**: serde_json 1.0.149, workspace-wide — `cargo tree -i
  serde_json@1.0.149` reached 134 `wo-*` edges including **wo-x2t-wasm and
  wo-renderer-wasm (the wasm bundle)**, where a parse stack overflow crashes
  a browser tab. This was the one that mattered.
- **Eliminated**: lockfile bump `cargo update -p serde_json` -> 1.0.157
  (upstream fix).
- **Contained (defense-in-depth, kept)**: the JS/collab channel into the
  wasm bundle (`apply_op` -> `apply_op_ordered`,
  core/crates/wo-renderer-wasm/src/lib.rs) now parses through
  `wo_common::bounded_json` (core/crates/wo-common/src/bounded_json.rs):
  a 1 MiB size cap and a **linear, non-recursive** nesting pre-scan reject
  pathological input *before* serde_json runs. Depth bound = 127, pinned to
  serde_json's own measured default (serde_json-1.0.157/src/de.rs:63
  `remaining_depth: 128`; errors "recursion limit exceeded" exactly at
  nesting depth 128, test-verified). The 1 MiB cap is POLICY (serde_json
  sets no size cap — grep of its de.rs), sized generously above any
  observed op payload.
- **Tests**: 5 module tests in bounded_json.rs (100k-deep input rejected by
  the pre-scan; brackets-in-strings not miscounted; oversize rejected;
  depth-127 parses / depth-128 rejected; malformed surfaces serde_json's
  error) + 3 boundary tests in
  core/crates/wo-renderer-wasm/src/op_bound_tests.rs (the exported
  `apply_op` rejects the pathological input with the gate's message and
  provably without running the parser; oversize rejected; legitimate
  ModelOp still parses).

### RUSTSEC-2026-0659 — serde_json: `bool` map key -> non-UTF-8 error message

- **Was**: same graph as above (workspace-wide, wasm bundle included).
- **Eliminated**: lockfile bump -> serde_json 1.0.157 (>= 1.0.156 required).

### RUSTSEC-2026-0649 — serde_json: `RawValue` from Map skips JSON validation

- **Was**: same graph as above (workspace-wide, wasm bundle included).
- **Eliminated**: lockfile bump -> serde_json 1.0.157 (>= 1.0.157 required).

### RUSTSEC-2026-0592 — url: stack overflow in `Url::origin()` on nested `blob:` URLs

- **Was**: url 2.5.8; `cargo tree -i url@2.5.8` reached identity-service
  (directly and via ldap3 0.12.1 and oauth2 5.0.0), reqwest consumers
  (api-gateway, identity-service, mcp-server, wo-docserver), and server_fn
  (word-dom dev-dependencies only) — server-side parse surface.
- **Eliminated**: lockfile bump `cargo update -p url` -> 2.5.9
  (>= 2.5.9 required; form_urlencoded 1.2.2 -> 1.2.3 came along).

### RUSTSEC-2026-0620 — curve25519-dalek 5.0.0: AVX-512 scalar-mul arithmetic bug

- **No longer reachable**: see the premise note above. The advisory was
  severed from the graph by the oauth2 migration (openidconnect is gone
  from Cargo.lock). Nothing to bump; re-introducing openidconnect would
  re-open it.

## Warning-class dispositions (`cargo audit` warnings, not vulnerabilities)

| crate | ID | disposition |
|---|---|---|
| chrono 0.4.45 | RUSTSEC-2026-0543 | allowed in `.cargo/audit.toml` with reason; replacement (jiff/time) is a cross-cutting services migration — tracked, revisit date = the whole ignore list's next review |
| paste 1.0.15 | RUSTSEC-2024-0436 | allowed — upstream leptos 0.8.23 -> either_of 0.1.9 pins it; no downstream bump exists |
| rustybuzz 0.20.1 | RUSTSEC-2026-0206 | allowed — direct dep of wo-renderer (shaping); no upstream successor published |
| ttf-parser 0.20.0 + 0.25.1 | RUSTSEC-2026-0192 | allowed (one advisory, two in-graph versions via fontdue + rustybuzz/swash); parser-only surface on fonts we render |
| anyhow 1.0.102 | RUSTSEC-2026-0190 (unsound) | **bumped** 1.0.102 -> 1.0.105 |
| rustix 1.1.4 | RUSTSEC-2026-0486 (unsound, xattr) | **bumped** 1.1.4 -> 1.1.7 |
| pin-project-lite 0.2.17 | yanked | **bumped** 0.2.17 -> 0.2.19 (un-yanked) |
| secure-gate 0.9.0-rc.12 | yanked (no advisory ID) | **FINDING — cannot be silenced**: `cargo audit` has no ignore mechanism for yanked crates (the ignore list takes advisory IDs only), and the crate cannot be updated: `cargo update -p secure-gate --dry-run` and `cargo update -p msoffice-crypto --dry-run` both report "Locking 0 packages" — msoffice-crypto 0.1.0-rc.5 (no newer release) pins it. It is a warning, not a vulnerability; `cargo audit` exits 0 with it present. Revisit when msoffice-crypto publishes a release that drops it. |

## Verification (run 2026-12-29 in this worktree)

- `cargo audit` -> exit 0, `0 vulnerabilities`, `1 allowed warning`
  (secure-gate, yanked — see finding above).
- `cargo test -p wo-common --lib bounded_json` -> 5 passed.
- `cargo test -p wo-renderer-wasm --lib op_bound` -> 3 passed.
- Full floor re-verified with the acceptance gate: fmt, clippy
  `-D warnings`, workspace lib tests.

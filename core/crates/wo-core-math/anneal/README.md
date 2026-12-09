# wo-core-math — Anneal verification receipt (release artifact)

**What is proven (SCOPED):** the hoisted degenerate branch of the fit rule,
`wo_core_math::fit_zoom_empty_page() -> u32`, always returns exactly `100`,
terminates, and never panics — verified by `cargo-anneal` 0.2.0-alpha.16
(Lean 4 kernel replay, 0 `sorry`, axioms `[propext]`, bwrap-contained
elaboration). Receipt: `receipt.json`, `status: selected_unit_verified`.

**This is a [SCOPED] verification**: only 1 of the 12 required crate bodies is
verified. The remaining 11 bodies (the `u64` revision bookkeeping predicates and
the `f64` fit-percent functions) are OUTSIDE the verified unit — Anneal's scalar
MIR profile does not capture `f64` constants/operations, so whole-crate
verification is not possible for this crate today. Do not read this receipt as
a whole-crate guarantee.

## Reproduce

```sh
cd core/crates/wo-core-math
PATH=<cargo-anneal-bindir>:$PATH cargo anneal verify \
  --request anneal/request.json --receipt-out anneal/receipt.json
```

The request pins the scope (`selected_unit`, root `fit_zoom_empty_page`) and the
proof (`Spec.lean` / `Proof.lean`, this directory). The same files are mirrored
under `proof/` for the `cargo anneal init` starter layout.

Note: the `--manifest-path` Cargo shortcut documented by `cargo anneal verify
--help` is structurally unavailable in this repository — the repo-root
`.cargo/config.toml` sets a `[target]` table (required for wasm32 getrandom),
which the shortcut rejects fail-closed. The `--request` flow above is the
supported path here. The CI job (`.github/workflows/wasm.yml`, manual
`workflow_dispatch` only) uses exactly this command.

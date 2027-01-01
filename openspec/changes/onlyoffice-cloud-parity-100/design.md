## Context

- Ledger semantics: `wo-test-harness/census/ledger/build.py` lines 11–16 define
  L0–L4; terminal condition L1==0 holds since 2026-12-28 (X11-AUDIT) and was
  re-proven 2026-12-31.
- Baseline (2026-12-31, server `c9737d871`, harness `b036081`): 549 rows —
  L2 176, L3 151, L4 222; effect cohorts 289/328 proved; ODT keep 57/94;
  conversion 236 pairs (26→20 formats); collab durable CRDT done.
- Open pools by bucket (L4/L2 evidence, cohort refusals, ODT losses):
  96 ctx-menu rows · 38 shortcut rows (~half browser-native N/A candidates) ·
  21+ dialog rows · equation/OMML family · L2→L3 persistence markers ·
  39 cohort refusals · 37 ODT rows · service items (version history, WOPI locks,
  conversion matrix).
- Campaign machinery proven: wo-cohort-zero closed 21 cohort gaps in one day with
  RED-proven gates; af retries keep branch work; priority = higher number first.

## Goals / Non-Goals

- Goal: one enforceable parity-100 metric + the campaign that drives toward it.
- Non-goal: PDF authoring, VBA execution, desktop print — owner N/A re-tiering only.

## Decisions

- **Metric over narrative**: parity-100 is a computed number from committed
  artifacts, not a prose claim. Gate: `parity100-metric.py`.
- **N/A is an owner act**: workers may not re-tier; the N/A set lives in the spec
  and is diffed by the gate.
- **Buckets over monolith**: the campaign is staged (ctx-menu → shortcuts/persist →
  dialogs/equation → L2→L3 sweep → service surface → final re-emission), each with
  its own floor, so progress is visible per bucket and no task blocks on another.
- **Honest refusals stay until re-tiered**: pdf planes, object/network layers stay
  named refusals; the metric counts them as gaps until the owner re-tiers them N/A.

## Risks / Trade-offs

- L2→L3 (176 rows) is the long tail: many are one serialization marker each, but
  176 probes is real calendar time even at campaign speed.
- Equation/OMML is the largest single capability (one parser + renderer), not a
  row-by-row grind.
- Conversion matrix expansion touches the shared ConversionRouter — regression
  risk to existing 236 pairs; gate must diff the formats note before/after.

## Why

World-Office currently holds the **surface terminal condition** (ledger L1 = 0: every
ONLYOFFICE control exists and acts), but full cloud parity is not formally defined or
measured as a single number. Users ask "how close to ONLYOFFICE are we?" and there is
no pinned denominator, no N/A re-tiering rule, and no service-surface checklist. This
change defines **100% ONLYOFFICE cloud parity** as an enforceable metric, so every
future campaign can be scored against one gate instead of ad-hoc arguments.

## What Changes

- New capability spec `onlyoffice-cloud-parity` defining the parity-100 metric:
  denominator, level semantics, N/A re-tiering rules, service-surface requirements,
  and the acceptance gate.
- New acceptance gate `parity100-metric.py` (harness) that computes the metric from
  the committed artifacts (`ledger.json`, `effect-probe-results.json`,
  `census-odt` keep-rate artifact, docserver formats endpoint) and fails loudly on
  any regression below the pinned floors.
- A comprehensive af campaign (`wo-parity-100`) executing the buckets the metric
  exposes (see `tasks.md`).

## Non-Goals

- Becoming a PDF *authoring* tool (the pdf editor's immutability planes stay honest
  refusals until the owner re-tiers them).
- Desktop-only surface (VBA macros execution, print-to-device) — re-tiered N/A by
  owner directive, not implemented.
- Browser-native selection shortcuts (Ctrl+Shift+PageUp etc.) — N/A for a web editor,
  re-tiered explicitly.

# onlyoffice-cloud-parity

## ADDED Requirements

### Requirement: The denominator is the ONLYOFFICE feature matrix
The parity denominator SHALL be the 549 rows of
`wo-test-harness/census/ledger/ledger.json` (the OO feature matrix: every ONLYOFFICE
control, menu item, dialog, shortcut, backstage item, ctx-menu row, statusbar item),
MINUS the explicit N/A set (see next requirement). The denominator SHALL be recomputed
from the ledger build, never hard-coded in prose.

#### Scenario: metric computed
- **WHEN** the parity-100 gate runs
- **THEN** it reads `ledger.json` totals and the N/A set, computes
  `applicable = total_rows - n_a_rows`, and reports both

### Requirement: N/A rows are re-tiered explicitly, never silently
A row SHALL leave the denominator ONLY as `n/a` with a named reason in the N/A set,
approved by the owner. The standing N/A classes are: (a) browser-native selection /
caret shortcuts (web editor owns the caret); (b) desktop-only features (VBA macro
execution, OS print dialogs); (c) pdf-canvas immutability planes (AcroForm authoring,
insert, redact on the pdf editor) — re-tierable ONLY by owner directive, because
closing them means building a PDF authoring engine. Each N/A row keeps its ledger
row with an `n/a` note; the row is never deleted.

#### Scenario: a worker proposes a new N/A
- **WHEN** a worker believes a gap is structural
- **THEN** the gate does NOT accept it as n/a; only the owner re-tiers (commit to the
  N/A set in the spec), and the ledger row is annotated, not removed

### Requirement: 100% means every applicable row at L4 fidelity
The metric SHALL be computed per the ledger's own level semantics (`build.py`): L0 missing, L1 surface, L2 acts,
L3 persists (mutation survives save→reload), L4 fidelity (output semantics match
OO's own document for the same op). **parity-100 = applicable rows at L4 / applicable
rows == 100%**, AND the browser-level effect cohorts carry zero verdict-less rows and
zero unexplained refusals, AND the ODT canonical keep-rate is 94/94, AND the service
surface (below) is complete.

Baseline measured 2026-12-31 (merged main `c9737d871`, harness `b036081`):
L0 0 · L1 0 · L2 176 · L3 151 · L4 222 of 549 → **L4 share 40.4%**, L3+ 67.9%.
Effect cohorts: 289 proved / 39 honest refusals of 328. ODT keep-rate 57/94.

#### Scenario: parity-100 reached
- **WHEN** all applicable rows are L4, cohorts 328/328 proved, ODT 94/94, service green
- **THEN** `parity100-metric.py` exits 0 and prints PARITY-100

### Requirement: Browser-level floors are one-way
The effect-cohort register (`effect-probe-results.json`) SHALL keep its discipline:
proved only up, refusals only down, verdict-less always 0. The remaining 39 refusals
(pdf 25, presentation 8, sheet 5, visio 1) SHALL each be either implemented (flips to
proved by probe-visible DOM effect) or owner-re-tiered N/A. A gap SHALL NOT flip to
proved without a non-empty effect string.

#### Scenario: a cohort gap is closed
- **WHEN** a worker implements one of the 39 refusals
- **THEN** the re-vendored register shows proved up by one, refusals down by one,
  verdict-less still 0, and the flipped row carries a non-empty effect string

### Requirement: ODT canonical lane reaches 94/94
The ODT keep-rate (currently 57/94; 37 lost rows named: 11 math · 8 embedded chart ·
7 styles · 4 tracked-changes · 3 block mapping · 2 draw:frame · 1 sectPr page-layout ·
1 fields) SHALL reach 94/94, or each still-lost row SHALL carry a named structural
reason re-approved by the owner (the standing deferral set). No NEW lost row without
a named reason.

#### Scenario: keep-rate re-measured
- **WHEN** the ODT census walk re-runs on merged main
- **THEN** keep-rate is reported as survived/94 with every lost row named, and the
  gate fails if a lost row lacks a named structural reason

### Requirement: The cloud service surface is part of parity
"Cloud feature of ONLYOFFICE" includes the DocumentServer surface, not just the editor:
(a) WOPI host integration + `/hosting/discovery` — DONE (oCIS collaboration service,
wo-docserver proxy); (b) conversion API — currently 236 pairs, 26 source / 20 target
formats; SHALL grow to cover the ONLYOFFICE ConvertService matrix (~60 formats incl.
csv, docm, dotx, mht, htmlz, txt→pdf) or each missing family SHALL be a named,
owner-approved deferral; (c) durable co-editing — DONE (Tombstone-RGA CRDT persisted
per doc, presence); (d) version history + restore UI on top of the durable CRDT —
OPEN; (e) WOPI lock / checkin-checkout surface — OPEN.

#### Scenario: service surface checked
- **WHEN** the parity-100 gate runs
- **THEN** it probes `/api/conversion/formats` on the staging converter, checks the
  collab restore path, and reports each service item DONE / OPEN / DEFERRED(named)

### Requirement: The metric gate is the single source of truth
`census/ledger/parity100-metric.py` SHALL compute the metric from committed artifacts
only, exit non-zero on any floor regression, print the full breakdown, and be the
acceptance gate of every parity campaign task. Floors never loosen; a regression is
a FINDING.

#### Scenario: a floor regresses
- **WHEN** any bucket lands a change that drops a proved count, raises verdict-less
  above 0, or lowers the ODT keep-rate
- **THEN** the gate exits non-zero, prints the regressed line as FINDING, and the
  task does not merge

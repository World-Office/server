# wo-complete-gate (X11) — the final audit: every census + gate on merged HEAD

Written 2026-12-28 on main @ 3c9d22b66 (af: X10-ACTS — visio effect cohort).
Seeded ONLY by measured artifacts — every number below is quoted from a file
that exists today (harness `/home/weiss/git/World-Office/wo-test-harness`,
server `/home/weiss/git/World-Office/server`). This is X11 of the completion
roadmap (`server docs/superpowers/plans/2026-12-24-completion-roadmap.md`):
"the final audit (harness-only, 2 tasks)" — X11-AUDIT re-runs EVERY census +
gate on merged HEAD and measures the terminal-condition checklist; X11-ROADMAP
rewrites `ROADMAP.md` to the closed state. No server code is written here:
a red gate in X11 is a FINDING (named in the audit artifact), never a fix
trigger — a fix would need its own campaign and would invalidate the audit.

## The measured base (floors derive from this, never inherited)

| what | measured value | artifact (greppable) |
|---|---|---|
| Feature ledger | **544 rows; totals L0 0 / L1 0 / L2 171 / L3 151 / L4 222** (generated 2026-12-28T18:37) | `wo-test-harness census/ledger/ledger.json` — `jq '.totals, (.features|length)'` |
| Terminal condition L1=0 | **already TRUE** on the current ledger (L1 0, L0 0) | same `ledger.json` totals; the L1→0 climb is INDEX.md's L-DETECT/L-RESCORE record |
| ODT keep-rate | **57/94 survives** (fresh X6 re-walk 2026-12-27, server HEAD e5a7261a, `distNewerThanHead=true`); still-lost 37 = the named structural register: 11 math · 8 embedded chart · 7 styles · 4 tracked-changes · 3 block mapping · 2 draw:frame · 1 sectPr page-layout · 1 fields | `wo-test-harness knowledge/ODT-PLANE.md:29` (keep-rate) and `:160-168` (histogram); artifact `census/census/census-odt-acts.json` |
| Word ribbon gates | gaps **0 of 214 (ok 157, err 19, DEAD 0)**; spec `--check` up to date (12 tabs / 56 groups / 205 controls); oosurface **10/10 tabs PASS** (8 at 100%, ins/review 93%, 0 findings); fullframe pixel match ≥ 90; ai-roundtrip ALL PASS | `wo-test-harness knowledge/GATES.md` §"Command strings"; runners `server apps/web/apps/ribbon-leptos/gate/gaps.sh`, `tools/gen-ribbon-spec.mjs`, `gate/oosurface/score-tab.sh`, `gate/oosurface/fullframe.sh`, `gate/ai-roundtrip.sh` |
| Fleet effect cohorts | committed counts: **sheet 89/100 proved · presentation 104/128 · visio 31/35 · pdf 40/65** (264 proved, 64 named honest refusals, 0 verdict-less). X7–X10 are re-running these right now — the audit measures whatever the merged HEAD holds, with "no regression vs the committed artifact" as the floor | `server apps/web/apps/<sheet,presentation,visio,pdf>-leptos/gate/effect-results.json` — `jq '.counts'` |
| word-dom | **22/22 flows accepted; PARITY word-dom controls=35 ok=35 err=0 dead=0 gaps=0**; runner `gate/accept.sh --all` | `wo-test-harness knowledge/INDEX.md:122` (W-RESCORE block); `server apps/web/apps/word-dom/gate/accept.sh` |
| L3 roundtrip layer | **28/29 commands** survive editor → canonical save → odt→html → html→docx → fresh editor; the 1 gap is named in ROUNDTRIP-GAPS. KNOWN-STALE caveat, quoted: "roundtrip.cjs still defaults WO_EDITOR_DIR to the retired React editor; not re-run on Leptos" — the audit either re-points it at the Leptos editor or records the stale-runner state honestly | `wo-test-harness census/ledger/LEDGER-REPORT.md:3`; caveat `knowledge/INDEX.md:49-50` |
| Per-app depth censuses | pdf 43 controls · sheet 59 · slide 91 · visio 19 · word 11 tabs (all `ok=true`, 0 page errors, committed artifacts) | `wo-test-harness census/census-{pdf,sheet,slide,visio,word}-depth.json`; runners `census/census-react-<app>.cjs` (e.g. `census/census-react-pdf.cjs:81` writes the artifact) |
| Live-prod ribbon census | 11 tabs captured from live prod (`census-wo-leptos.json`, capturedAt 2026-12-11T10:50:01Z); the runner takes `CENSUS_WO_URL` | `wo-test-harness census/census-wo.cjs:13`; artifact `census/census/census-wo-leptos.json` |
| Prod editor | prod = `http://192.168.42.42:8082/word/` (measured driving prod before: GATES.md S-PROBE "prod :8082/word/ = ribbon-leptos @9bc363e26") | `wo-test-harness knowledge/GATES.md:118` and `:1597-1598` |
| Deploy tooling | `scripts/deploy-legion.sh` stages the six editors and "Verifies the live endpoints"; `tests/parity/deploy-appset.check.sh` pins that the deployed-sha verification cannot silently verify LESS than staging produces; `tests/parity/parity-report.sh` "refuses a vacuous total when any editor emits no PARITY line" | `server scripts/deploy-legion.sh:1-9`; `server tests/parity/deploy-appset.check.sh:1-8`; `server tests/parity/parity-report.sh` |
| Ledger truth guards | `census/ledger/build.py` + `coverage-check.py` (totals == scan) + `test-no-parked.py` + `stale-evidence.check.py` (all four green is the ledger's green) | `wo-test-harness census/ledger/` |

Seed gaps, stated plainly: there is no measured "prod ODT boot" artifact yet
(the prod leg was keydown/census-probed, never ODT-rebooted) — the floor
below therefore DERIVES the prod floor from what IS measured: prod answers on
:8082/word/ and drives the real bus (GATES.md:1597), and the ODT open leg
boots .odt through the mimetype sniff on any dist that has the X-ODT-OPEN
commit (ODT-PLANE.md §1, `0be97ac8`). The audit measures the combination for
the first time and prints the honest verdict either way.

## Campaign shape (AUDIT → ROADMAP, strictly serial)

The roadmap names two tasks. The roadmap's "GATES/INDEX regenerate" clause is
harness-repo work and lands in X11-AUDIT (it is the audit's own output
register); the ROADMAP.md rewrite is server-repo work and is X11-ROADMAP —
one af task edits one repo, so the split follows the files. One worker
(glm-flash, mcp OFF — af 0.7.3 crashes when an MCP memory-export dumps into a
worker log). Serial: ROADMAP consumes the audit artifact.

### X11-AUDIT (harness, AUDIT+LEDGER, glm-flash)

Re-run EVERY census + gate on the merged server main dist and on prod; land
the terminal-condition checklist as `census/ledger/COMPLETE-GATE.md`.

- CENSUS: `census-wo.cjs` against prod (`CENSUS_WO_URL=http://192.168.42.42:8082/word/`)
  and the per-app depth walkers (`census-react-<word,sheet,slide,visio,pdf>.cjs`)
  against a dist built from merged main (`flock /tmp/wo-trunk.lock; scripts/build-word-wasm.sh`;
  dist mtime > HEAD or rebuild — the ODT-PLANE `distNewerThanHead` discipline).
- GATES (server tree, read-only runs, results quoted into COMPLETE-GATE.md):
  `gaps.sh` (GAPS 0 of N, DEAD 0), `gen-ribbon-spec.mjs --check`,
  `oosurface/score-tab.sh` per tab (10/10 PASS), `oosurface/fullframe.sh --min 90`,
  `ai-roundtrip.sh` (ALL PASS), the four `gate/effect.sh` cohorts
  (`WO_DOCSERVER_URL=http://192.168.42.42:8082`,
  `PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright`) judged against
  the committed `gate/effect-results.json` (byte-identical reproduction is the
  X-RESCORE bar; counts ≥ committed is the floor), `word-dom gate/accept.sh --all`,
  `census/ledger/roundtrip.cjs` (re-pointed at the Leptos editor or the stale
  runner recorded honestly), `tests/parity/deploy-appset.check.sh` +
  `tests/parity/parity-report.sh` (deploy green, read-only — no re-deploy).
- LEDGER: re-vendor any drifted cohort via `census/ledger/effect-probe.py`,
  rebuild with `census/ledger/build.py`, run `coverage-check.py`,
  `test-no-parked.py`, `stale-evidence.check.py`; regenerate
  `LEDGER-REPORT.md`; append the complete-gate entry to `knowledge/GATES.md`
  and `knowledge/INDEX.md` (the roadmap's "GATES/INDEX regenerate").
- TERMINAL CHECKLIST (each line PASS/FAIL, measured, never asserted):
  L1 = 0 · still-lost 0-or-deferred (the ODT register's 37 structural rows
  stay named L4 deferrals; any NEW still-lost row without a named reason is a
  FAIL) · totals == scan (coverage-check green, 544 rows) · deploy green
  (deploy-appset green + a PARITY line with gaps=0 per staged editor).
- PROD DOM VERIFICATION: on prod `:8082/word/` — (1) ODT BOOT: upload/boot a
  fixture .odt through prod's own open leg, canvas paints, 0 page errors →
  `PROD-ODT-OK`; (2) FLIPPED-SUBJECT ROUND-TRIP: ≥ 3 rows X6 flipped
  lost→survives (e.g. `page.a3`, `page.custom-margins`, `page.us-letter` —
  ODT-PLANE.md §2 survivor list) seeded on prod, saved ODT, rebooted on prod;
  each prints `PROD-FLIP-OK <row>` or `PROD-FLIP-STALE <row> <deployed-sha>`
  when prod's dist predates the flip (a deploy-freshness FINDING for the
  owner track — named, never faked).

Floor (hard, accept-gated): ledger 544 rows / L0 0 / L1 0, all four truth
guards green; ODT keep-rate ≥ 45/94 (X6's own hard floor; 57/94 is the
measured state to HOLD — below 45 is STOP-and-report territory); effect
cohorts 0 verdict-less controls with proved ≥ committed per app; word-dom
22/22 + PARITY gaps=0; ribbon gaps 0-of-N with DEAD 0 + spec --check clean +
oosurface 10/10; `PROD-ODT-OK` measured; COMPLETE-GATE.md carries every
checklist line with its rc. HONESTY RULE: a red gate lands in the report as
a finding — never loosen a probe, never re-tier a verdict by hand.

### X11-ROADMAP (server, DOCS, glm-flash, deps [X11-AUDIT])

Rewrite `ROADMAP.md` to the closed state from the audit artifact, never from
memory: basis of truth = `census/ledger/ledger.json` fresh totals +
`census/ledger/COMPLETE-GATE.md`; every campaign X1..X11 named with its
measured outcome (the fleet block's final per-app counts from the fresh
effect-results; the ODT lane's fresh keep-rate; word-dom 22/22); the
`## v1.0.0 readiness` checklist with owner items NAMED not executed
(`scripts/deploy-legion.sh` deploy-freshness, mirror sync via
`scripts/push-mirrors.sh`, the ODT register's structural remainders as the
standing L4-deferred set, Phase-4 Android/desktop still deferred per
ROADMAP.md @ 05d5eec6a). Points at `knowledge/GATES.md` / `INDEX.md` (which
X11-AUDIT already regenerated) as the measurement map.

Floor: ROADMAP.md rewritten on this branch, cites COMPLETE-GATE.md and the
fresh ledger totals, names all six staged editors (deploy-appset's derived
set), carries the readiness section with owner items named; every number in
it must agree with the harness artifacts (the gate script cross-reads
COMPLETE-GATE.md — no hand-copied numbers).

## Sequencing and conflict discipline

- X11-ROADMAP deps [X11-AUDIT] — strictly serial; the roadmap cites the audit.
- One ledger-writing campaign at a time: X11 launches ONLY after X7–X10 land
  (the roadmap's execution order: `all ─→ X11 complete-gate`). The shared
  dist serializes builds with `flock /tmp/wo-trunk.lock`; probes verify
  dist mtime > HEAD or rebuild.
- Plan doc committed and pushed BOTH remotes before launch
  (`scripts/push-mirrors.sh`); workers never push — af merges; the watchdog
  syncs mirrors after the campaign closes.

## Known traps (all measured, all quoted)

- **Bare `python3` on legion is a broken shim** (execs a deleted venv) —
  write `/usr/bin/python3` in every new script; a gate that cannot START
  fails loudly with the port named (GATES.md, the W-SERVER proof case).
- **Campaign-HOME gotchas**: an isolated campaign HOME has an EMPTY
  `~/.cache/ms-playwright` (chromium.launch dies) and a rustup home with no
  `wasm32-unknown-unknown` (E0463) — export
  `PLAYWRIGHT_BROWSERS_PATH=/home/weiss/.cache/ms-playwright`, add the wasm32
  target to the campaign rustup home (GATES.md L-DETECT block).
- **The effect cohorts reproduce `gate/effect-results.json` byte-identically
  when the environment is right** (E-RESCORE) — a diff that is only
  `ranAt`/`generatedAt` stamps is noise, not drift (the af-gate.sh
  restore_noise pattern).
- **`-p wo-ribbon-leptos` does not resolve** — the crate is not a root
  workspace member; `( cd apps/web/apps/ribbon-leptos && cargo test --lib )`.
- **A green gate never hides a gap** — honest failures are loud (500, exit 2);
  the B-LEDGER `slide`-gate lesson applies: fix the gate, not the world.
- **Stale prod is a finding, not a failure to hide** — if prod's deployed sha
  predates a flip, print the sha (deploy-freshness) and move on; the owner
  track runs `scripts/deploy-legion.sh`.

## Out of scope (X11 measures; it does not fix)

- No server-code changes: a red census/gate is recorded as a finding. Fix
  campaigns would invalidate the audit they run inside.
- No re-deploy of prod: `scripts/deploy-legion.sh` is named for the owner
  track, never executed by X11. All prod legs are read-only drives of the
  live editor.
- No new censuses for planes that have none (word-dom has no OO ribbon/dialog
  census — its manifests ARE the contract; INDEX.md W-RESCORE states this).
- No re-litigation of the ODT register's structural remainders (11 math ·
  8 chart · 7 styles · 4 track · 3 block · 2 frame · 1 sectPr · 1 fields —
  ODT-PLANE.md §4): they stay L4-deferred BY NAME, exactly as measured.
- No Phase-4 (Android/desktop) revival; no new format-conversion promises
  (the docserver's UnsupportedFormat answers stay honest).

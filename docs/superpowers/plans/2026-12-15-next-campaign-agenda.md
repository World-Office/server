# Agenda for the next comprehensive agentflow campaign

Measured 2026-12-15 on `ec3434217` (server) / `031fdd7` (harness). Every number below
is a measurement, not an estimate. Directive standing: **cloud only** — Phase 4
(desktop/mobile) stays deferred, prod editor auth stays OFF.

## Where the truth actually stands

Ledger: 544 rows — L0 2, **L1 247**, L2 220, L3 34, L4 41. The ceiling is L1, and
**126 of the 247 L1 rows carry NO evidence at all**. That is the campaign's raw
material; everything else is already at its measured ceiling.

The 126 unproven rows, by family:

| family | unproven L1 | what the evidence says |
|--------|------------|------------------------|
| `ctx`  | 43         | no WO surface exists (the Leptos ctx-menu ships 14 items; OO has 81 matched captions) |
| `page` | 26         | wrapping / bring-forward / send-backward / align — object-plane ops |
| `chart`| 15         | chart plane |
| `shortcut` | 15     | honest: the 8 wired ones now act on a local build, prod awaits deploy |
| `file` | 7, `plugins` 7, `insert` 4, other 9 | mixed |

Multi-editor effect-probe is **already at its ceiling**: 164/166 proved, and the
2 refusals are the docserver's own honest `UnsupportedFormat` for vsdx→png/svg
(`wo-docserver/src/pdf_png.rs` refuses rather than fake it). `--check` is fresh.
Gaps lane: **0 of 206**, parity **TOTAL gaps=0 across 6 editors**. Ribbon spec
12 tabs / 56 groups / 216 controls, `--check` up to date.

## Priority 1 — `wo-ctx-menus` (the largest provable gap: 43 rows)

The single biggest block of unproven rows, and the surface is **already built** —
it just isn't populated. `apps/web/apps/ribbon-leptos/src/ribbon/context_menu.rs`
ships `ITEMS` with 14 `CtxItem::Cmd` entries (`cut`, `copy`, `paste`,
`printSelection`, `pageBreak`, `keepLines`, `paragraphSettings`, `addComment`,
`link`, `formattingAsStyle`, `ai-assistant`), each rendered as
`button.ctx-item[data-ctx=<command>]` inside `#ctx-menu[role=menu]`.

OO side is measured: `census/census/census-ctx.json` — 166 captions, **81 matched**,
34 diverged, 50 n/a. Ledger has 115 `ctx.*` rows: 39 L2, 75 L1, of which **31 L1
rows already cite "WO surface elsewhere"** (the op exists in the ribbon, just not
in the ctx-menu) and **43 have no evidence at all**.

Three sequential tasks, each independently gate-able:

1. **X-CTX-PROBE** (harness) — a right-click acts phase, the sibling of
   `census-wo-shortcuts.cjs`: right-click a seeded target, read `#ctx-menu`'s
   `[data-ctx]` captions, record which OO matched captions WO actually offers.
   Same discipline: real interaction, byte-equal baselines, honest noops, no
   faked mutation. Floors: every one of the 14 shipped `data-ctx` commands has
   an acts entry; the census is rebuilt from a live run.
2. **X-CTX-WIRE** (server) — wire the 31 rows whose op already exists elsewhere
   into `ITEMS` (align-left/center/right/top/middle/bottom, merge-shapes,
   axis-titles, chart-title, data-labels, …). Cap per task, same as S-WIRE: a
   browser-owned or genuinely-missing op is **named with its mechanism**, never
   wired to a no-op. Gate: the re-probe must show each wired caption opening a
   real surface on a LOCAL build (the lesson from S-WIRE — prod cannot prove a
   new handler), plus sweep/gaps/parity/clippy unchanged.
3. **X-CTX-LEDGER** (harness) — build.py promotion for ctx rows from acts
   evidence, mirroring the shortcut promotion added in wo-shortcut-core
   (`mutated OR dialog`, gated on the probe's `via` provenance). Floors: ctx L2
   ≥ 39 + N wired, total L4 not lower, 544 rows.

Why first: biggest row count, surface already exists, the promotion machinery was
just built and is proven, and the OO census is already measured (81 matched).

## Priority 2 — the measurement lies it told — **DONE 2026-12-15 (`42f8dd6c2`)**

Three gates in `tests/parity/surfaces/` were aimed at the retired React editor and
**two of them passed by measuring nothing**:

- `command-liveness.cjs` scanned `[data-cmd]`; the Leptos ribbon emits **zero** of
  them, so it printed "0 shipped controls, ok — no dead controls" forever (and
  "141 DEAD controls" before the `#editor` boot fix — both numbers fiction). Its
  claim is already made honestly by the register sweep (206 controls, DEAD 0,
  NO-DISPATCH 0). **Deleted**; `af-gate.sh`'s liveness leg now runs that sweep and
  fails closed if `register.json` ever carries DEAD.
- `tab-census.cjs` counted `.ribbon-page[data-tab]`, which does not exist — it
  reported "0/12 tabs". Retargeted to `#tab-<id>` and `section.panel[data-tab]`:
  10 real tabs now measure above floor (home 54/44, insert 20/20, layout 30/18,
  view 15/13, plugins 25/13, …).
- `right-panel.cjs` staged the deleted `documenteditor-react/dist` as its UI
  fallback; now it says so and lets `_boot.cjs` refuse.

Verified after: gate-hygiene **8/8**, clippy **0 errors**, both remotes current.

**Two real product gaps this surfaced** — recorded as `skipped` (they still fail
the run loudly, never silently ok), and they are editor work, not census work:

- the `chart-design` tab is **unreachable in the app**: `spec.rs:3296` gates it on
  `ctx.chartSelected` and nothing in `ribbon-leptos` ever sets that flag;
- the `header-footer` contextual tab needs `#btn-edit-header`, which the Leptos
  Insert tab does not ship (its header-footer controls live under Layout).

These two belong in the next server-side campaign's scope — they are cheap, named,
and currently invisible to every green gate.

## Priority 3 — deploy-dependent truth (blocked on the owner, not on code)

Prod currently serves `77e5db7b`; the 8 wired shortcuts are on `ec3434217` and
**not in prod**. `tests/parity/shortcut-wire-results.json` is deploy-time truth:
8/8 wired and acting on a local build. The ledger deliberately does NOT claim
their promotion. Until the next deploy + re-probe, the shortcut rows stay honest
L1. Nothing to campaign here — it needs an owner action (deploy), then a
single re-probe run.

Also owner-owned and still outstanding: rotate the marketing-agent credentials,
rotate the traefik dashboard password, the vLLM latency dig on `:10801`, and the
`v1.0.0` tag/publish steps (the tag exists; `release-checklist.md` states the
publish is human-owned — no task may tag or publish).

## Deliberately NOT on the agenda

- **Phase 4 desktop/mobile** — deferred indefinitely by directive.
- **visdx→png/svg export** (the 2 effect-probe refusals) — needs a diagram
  renderer WO does not have. It is an honest refusal, correctly recorded; building
  a renderer is a product decision, not a campaign.
- **`page` (26) and `chart` (15) unproven rows** — both need object/chart plane
  work before any acts evidence exists. Queue after ctx: same probe pattern,
  larger surface build.
- **Phase 5** — private-repo-only.
- **Anneal universal property** — real Lean proof work, not agentflow-shaped.

## Sequencing and gates

P1's three tasks are sequential (probe → wire → ledger). Every gate gets the
RED/GREEN treatment before dispatch: prove it fails against today's state and
passes against simulated data, with `|| exit 1` on every heredoc'd python and
report-marker greps matched to the file that actually contains them (both cost
attempts in wo-shortcut-core). `EDITOR_UI_DIR=/home/weiss/editor-ui-latest` for
anything driving the contract runner. Re-read `tasks.json` after any gate run —
af rewrites it when a gate passes.

Suggested worker split: X-CTX-PROBE on the fast worker (harness, measurement),
X-CTX-WIRE on the stronger one (server, Rust + re-probe), X-CTX-LEDGER on the
fast one again. Expected yield if the 31 wired rows promote: ctx L2 39 → 70,
ledger L2 220 → 251, unproven L1 247 → 216.
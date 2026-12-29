# The completion roadmap: campaigns until World-Office is complete

Written 2026-12-24 on the merged state of X-BACKCLOSE (L3 172) and mid-flight
X-ODT. This is the master sequence — every campaign between here and the
terminal condition, with measured scopes, floors, worker assignments, and the
conflict discipline that lets them run.

## What "complete" means (the measurable terminal condition)

1. **The word ledger is terminal**: 544 rows, every row carrying fresh
   evidence at its honest ceiling —
   - **L3** (acts AND survives the round-trip) for everything document-model;
   - **L2-terminal** (acts; the effect is session/UI state — quoted reason;
     the 87 session-state shortcuts and the backstage tabs live here);
   - **L4-deferred** (documented won't-ship with probe evidence — the honest
     deferral register, re-tiered from L1-with-reason);
   - **L1 = 0** (no unmeasured rows; "present but unproven" is not terminal).
   - The still-lost register (2: insert.shape, insert.smartart) is either
     closed (shape) or L4-deferred by name (smartart).
2. **The serializer is complete on BOTH lanes**: docx keep-rate 122+/122 of
   the walkable mutation set (done — X-BACKCLOSE); the ODT lane measured
   (X-ODT, running) and its gaps closed or L4-deferred by name.
3. **Dialog depth**: every dialog field-complete vs OO or L4-deferred by
   name (the 27 L4 dialog rows re-decided).
4. **The plugin surface is real**: the manager lists/installs; ≥2 working
   AI-backed plugins (translator, thesaurus) via the existing litellm
   gateway — or the whole tier honestly L4-deferred.
5. **The app fleet reaches the word standard**: sheet, presentation, pdf,
   visio each with census → acts → ledger at the same evidence bar (pdf is
   at 15.8% ribbon coverage today — the biggest gap in the fleet).
6. **The completion gate passes**: every census + gate re-run on merged HEAD
   AND on prod; GATES/INDEX regenerated; totals == scan; deploy green;
   ROADMAP.md rewritten to the closed state; v1.0.0 readiness checklist.

**The owner track is NOT an af campaign** (standing): marketing-agent creds,
traefik admin password, BrowserMCP §7, v1.0.0 publish, the `main`-not-ff PR
flow, Phase 4 desktop (deferred — cloud only).

## Ledger policy decision (recorded here, applied by the LEDGER campaigns)

L1-with-reason is not terminal. The ~96 L1 rows carrying explicit
unshipped/deferral reasons and the probe-measured noop/unshipped rows are
**re-tiered to L4** (documented gap, probe evidence kept) by the LEDGER
campaigns. L1 is reserved for genuinely unmeasured rows and drains to 0.
L2 stays only with a quoted session/UI reason (never as "not yet wired").

## The campaign sequence

Each campaign follows the proven shape: WIRE (glm-54, server code) → PROBE
(glm-flash, measurement) → LEDGER (glm-flash, promotion). Measurement-only
campaigns are PROBE+REPORT. Floors DERIVED FROM MEASUREMENT, never
inherited (the X-CTX2 lesson). Workers never push — af merges.

### X1 wo-l1-close — drain L1 to zero (harness-ledger, 3 tasks)
Measured scope: **192 L1 rows** — 14 no-evidence (references.bookmark,
plugins.×7, review.thesaurus…), ~96 with explicit deferral reasons, ~82
probe-invisible clipboard/shortcut rows (file.copy-ctrl-insert,
nonprinting-characters…).
- **X1-MEASURE** (flash, harness): fresh acts for ALL 192 — the census-acts
  pattern (act / noop / unshipped / probe-invisible with quoted evidence).
  Floor: 192/192 measured, ≥40-char evidence each, controls behave.
- **X1-WIRE** (glm-54, server): wire the commands the measurement found
  (bookmark ops exist? thesaurus via /ai/generate — grep first; only onto
  existing or new OWNED-registry ops; no fake bindings).
- **X1-LEDGER** (flash, harness): promotions (act→L2, act+persist→L3), the
  L4 re-tiering of every honest deferral (the policy above), L1 → 0.
  Floors derived from X1-MEASURE.

### X2 wo-l2-terminal — settle the 52 non-shortcut L2 rows (mixed, 3 tasks)
Measured scope: backstage tabs (file.draw/layout/references/collaboration/
protection/view/plugins — terminal-L2 UI surfaces with quoted reasons),
formatting.multilevel-list, insert.drop-cap, insert.shape, insert.smartart,
and the remaining persistence candidates.
- **X2-MEASURE** (flash): the full walk on the current build.
- **X2-WIRE** (glm-54): close what's closable (multilevel-list numbering
  definitions, drop-cap into the paragraph model — grep the ops registry
  first).
- **X2-LEDGER** (flash): persist→L3; terminal→L2 with quoted reason;
  shape/smartart route to X3/X4 outcomes.

### X3 wo-shape-persist — the shape serializer campaign (server-heavy, 3 tasks)
The last real docx gap: insert.shape acts but drops on round-trip. The
serializer carries image/chart/header parts; shapes need the
wps/drawingml shape parts written and parsed back (grep
wo-ooxml/serializer/parts — the pattern exists).
- **X3-WIRE** (glm-54): shape parts in the docx serializer + the parser
  leg; the round-trip gate extends gate/backclose-roundtrip.cjs's
  subjects. RED: today's measured lost verdict.
- **X3-PROBE/LEDGER** (flash): the shape walk + promotion.
- **smartart: L4-deferred by name** in the same LEDGER task — OO's diagram
  data model + layout engine is a product of its own; document, never fake.

### X4 wo-dialog-depth-2 — the 27 L4 dialogs (server-heavy, 2 tasks)
The dialog-depth campaign deferred 27 dialogs with documented reasons. This
campaign re-decides each: field-complete depth (the fields the OO dialog
exposes, the model effects, the persistence) or re-confirm L4 with fresh
probe evidence. glm-54 WIRE per dialog batch; flash probes.

### X5 wo-plugins-ai — the plugin surface becomes real (mixed, 3 tasks)
plugins.×7 at L1, plugin-manager at L1. The litellm gateway (glm-5.4 +
glm-5.3-flash) makes translator and thesaurus REAL (the /ai/generate path
is wired and gated); ocr via the vision model; youtube/zotero/mendeley/
speech-input L4-deferred with reasons if the embed/clip/paste surfaces
don't exist. WIRE: the plugin manager lists/loads; the two AI plugins work
end-to-end (gate: plugin act → model/insert effect → round-trip).

### X6 wo-odt-serde — close the ODT keep-rate (seeded by X-ODT-REPORT, running)
X-ODT's REPORT names the ODT serializer's gaps. This campaign closes them
to a target derived from the measured keep-rate (the docx precedent:
measured-first, then the gap register is the task list), or L4-defers the
structural remainder by name. NOT PLANNED IN DETAIL until X-ODT-REPORT
lands — the plan doc references it.

### X7–X10 wo-app-fleet — pdf, sheet, presentation, visio (the biggest block)
Each app gets the word treatment, as its own campaign:
- **X7 wo-app-pdf** (pdf at 15.8% ribbon coverage — 9/57 controls): ribbon
  parity first (the wo-oosurface pattern), then census → acts → ledger.
- **X8 wo-app-sheet**, **X9 wo-app-presentation**, **X10 wo-app-visio**
  (visio 58.3%): same shape, per-app censuses already reconcile at L2 —
  the campaigns drive them to the word standard.
Sequenced AFTER the word-ledger campaigns (X1–X6): the fleet campaigns
reuse every pattern the word campaigns will have finalized. Parallelism:
WIRE tasks are file-disjoint per app (apps/web/apps/<app>-leptos/) and may
run concurrently; PROBE tasks serialize on the shared dist (flock
/tmp/wo-trunk.lock — proven).

### X11 wo-complete-gate — the final audit (harness-only, 2 tasks)
- **X11-AUDIT** (flash): re-run EVERY census + gate on merged HEAD; the
  terminal-condition checklist measured (L1=0, still-lost 0-or-deferred,
  totals==scan, deploy green); a prod DOM verification of the completion
  sample (a flipped subject round-trips on prod, ODT boots on prod).
- **X11-ROADMAP** (flash): rewrite ROADMAP.md to the closed state; GATES/
  INDEX regenerate; the v1.0.0 readiness checklist (owner items named,
  not executed).

## Conflict discipline (the rules that let these run)

- **One ledger-writing campaign at a time** (census/ledger/build.py is the
  shared serial resource). Measurement-only campaigns (PROBE/REPORT into
  NEW artifact files) may run concurrently with a LEDGER campaign — the
  X-BACKCLOSE/X-ODT overlap is the precedent.
- Server-code WIRE campaigns run in parallel only when file-disjoint
  (shape serializer parts ≠ dialog ops ≠ plugin infra ≠ per-app dirs);
  af merges to main keep clean.
- The shared dist serializes builds with `flock /tmp/wo-trunk.lock`;
  probes verify dist mtime > HEAD or rebuild.
- Every campaign: plan doc committed + pushed BOTH remotes BEFORE launch;
  floors grounded by a real mini-probe or a quoted measured base; honest
  STOP-and-report on unreachable floors.

## The execution order (dependency-true)

```
X-ODT (running) ──→ X6 wo-odt-serde
X1 l1-close ─→ X2 l2-terminal ─→ X3 shape-persist ─→ X5 plugins-ai
                                 └→ X4 dialog-depth-2 (parallel with X3)
X1..X6 (word terminal) ─→ X7 pdf ─→ X8 sheet ─→ X9 presentation ─→ X10 visio
all ─→ X11 complete-gate ─→ v1.0.0 readiness (owner track)
```

X1 can start once X-ODT's harness tasks finish (the ledger-writing
serialization rule); X4/X5 start after X2 (they consume the re-tiered
register). The fleet block is the long pole: budget it as four
word-campaign-scale efforts.

---

# The owner track — the three named findings + v1.0.0 readiness (X12–X15)

Added 2026-12-28 after X11-AUDIT closed the completion block. Every floor below is
read from a committed X11 artifact (`wo-test-harness/census/ledger/
complete-gate-results.json`, `complete-gate-logs/`); the audit's rule stands —
**a red gate is a FINDING, recorded, never loosened** — so each campaign either
fixes the code so the gate passes honestly, or records why the gate's premise
is wrong. Never re-tier by hand.

## X12 wo-ribbon-height — the +26px ribbon drift (oosurface 0/10 → 10/10)

The audit's `oosurface` gate: **0/10 tabs pass against a floor of 10/10**. The
uniform finding on EVERY tab (verdict-home.json etc.): `"height: WO ribbon ends
at 142px, OO toolbar at 116px (+26px of document space)"`. Coverage itself is
in-spec — 100% on home/draw/layout/links/protect/view/plugins/ai, 92.86% on ins
and review (one declared missing each). So this is ONE root cause, not ten:
the WO ribbon row is 26px taller than OO's toolbar.

Fix surface: the ribbon row's box model in `apps/web/apps/ribbon-leptos/`
(the row that renders the census'd 12 tabs / 56 groups / 217 controls) —
control height, row padding, and the tab-bar row count (verdict records
`rows: [2, 2]` for both, so the drift is per-row height, not an extra row).
The gate measures the rendered DOM on the served dist, so the fix is CSS/layout
in the app, verified by re-running the oosurface capture.

Floor: **oosurface 10/10** (the audit's own floor) on the merged dist, with
coverage unchanged-or-better (ins/review stay >= 92.86%). Zero extra-live
controls may be introduced to win it.

## X13 wo-roundtrip-honest — the known-stale roundtrip runner

`census/ledger/roundtrip.cjs` carries its own caveat: the default `WO_EDITOR_DIR`
points at the **retired React editor**, so the committed evidence stays 28/29
while the app under test is not the app that ships. The audit re-pointed it at
the merged dist and ran it twice: **`roundtrip: 25/28 survived (commands 24/27),
level3=25`**, with three NAMED regressions — **indent, insertPageNumber,
outdent**. Vendoring that fresh file trips `build.py`'s L3 >= 187 floor (build
rc=1), which is why the committed evidence stands.

Two honest outcomes, in order:
1. **Fix the three named regressions** in the engine/ops (indent, outdent,
   insertPageNumber — the fresh walk names them, the docx lane keeps them), then
   the fresh walk should reach >= 28/28 and the L3 floor clears without loosening.
2. **Re-point the runner's default** at the shipped editor so the committed
   evidence measures the real app, and re-bake from the merged dist.

Floor: fresh walk **>= 28/28 survived** (commands >= 27/27) on the merged dist
AND `build.py` green at the unchanged L3 floor AND `WO_EDITOR_DIR` default
pointing at a dist that actually ships. No hand-edited artifacts.

## X14 wo-depth-walkers — word 0/4, slide + pdf TIMEOUT

The audit's depth-walker lines (`complete-gate-emit.py:203-205`): sheet 4/4 and
visio 4/4 PASS, but **word ok=false 0/4** and **slide + pdf TIMEOUT** (page
closed at 240s, no fresh artifact written — the committed
`census/census-{slide,pdf}-depth.json` stay as-is).

Root cause named in the audit: word's walker `census/census-react-word.cjs`
writes `census/census-word-depth.json` using **React-era selectors** (`.de-*`,
`#file-menu`, `#btn-file`) against a URL that serves the vanilla
`documenteditor-wysiwyg` — and its four checks (mounted / overlay-opened /
file-menu-open / `file-menu-dialogs>=5`) are the React app's contract. The
leptos word app has its own surfaces (the ribbon + its dialogs), so the walker
measures nothing and reports 0/4.

The work: a leptos-native word depth walker (same four-check shape, the live
selectors — the X-ODT/gate house style reads the DOM it drives, not a guess),
plus a **bounded** slide and pdf walk (the 240s page-close is a timeout bug,
not a product finding — the walkers must fail loudly and write a partial
artifact rather than vanish).

Floor: **word 4/4** from a walker that drives the shipped leptos app; slide and
pdf each write a FRESH artifact (pass or named fail, never a vanished run);
`complete-gate-emit.py` re-runs green with the fresh artifacts; sheet/visio
stay 4/4 (no regression).

## X15 wo-v1-readiness — the release gate (harness-only, last)

Not a feature campaign: the readiness verdict. Re-run EVERY census + gate on the
merged HEAD after X12–X14 land, emit `complete-gate-results.json` fresh
(`complete-gate-emit.py`), and write the v1.0.0 verdict into ROADMAP.md:
what passes at floor, what remains a named finding, and what an owner must
decide before a tag. The `terminal` block must stay green (L1_zero,
still_lost_deferred, totals_eq_scan, deploy_green) and the ledger invariants
hold (544 rows, L1 0, totals == scan).

Floor: a fresh emitted audit artifact + a ROADMAP.md verdict section, both
committed. Zero invented numbers — every figure emitted from an artifact.

## The execution order (dependency-true)

```
X11 complete-gate (DONE, 2026-12-28 20:01)
   ├─→ X12 wo-ribbon-height   (server: the ribbon row's box model)
   ├─→ X13 wo-roundtrip-honest (server: 3 named regressions + the runner's default)
   └─→ X14 wo-depth-walkers    (harness: leptos-native word walker + bounded slide/pdf)
all ─→ X15 wo-v1-readiness (harness: re-emit the audit, write the verdict)
```

X12 and X13 are file-adjacent in the server repo but touch different surfaces
(ribbon CSS/layout vs engine ops + the census runner), so they MAY run
concurrently; X14 is harness-only and can run in parallel with both. X15 is
strictly last and serial (it re-emits everything). The ledger-writing
serialization rule still applies to X15.

---

# The review track — code review, optimization and tuning (X16–X18)

Added 2026-12-28 on the measured state of merged HEAD (server main, harness
main). Every number below was measured 2026-12-28 — read the commands, don't
take the prose on faith. The audit's rule stands: **measure, then claim**; a
"win" that the artifacts do not show is a finding, not a result.

## The measured base (what a review actually finds)

| axis | measured | command |
|---|---|---|
| scale | 39 core crates + 6 wasm apps, **323,646 tracked Rust LOC** | `git ls-files '*.rs' \| xargs wc -l` |
| tests | **2,831** `#[test]`/`#[tokio::test]` in core crates | `grep -rn '#\[test\]\|#\[tokio::test\]' core/crates/*/src/*.rs \| wc -l` |
| debt markers | **3** TODO/FIXME/todo!/unimplemented! in the whole tree | `git ls-files '*.rs' \| xargs grep -c ...` |
| clippy | **CLEAN under CI's `-D warnings` as of 7403faa62** — was 33 warnings. Fixed 2026-12-28: `cargo fmt --all` (242 files), `clippy --fix` (mechanical class), wo-ooxml `OpenField` private→pub(crate), 3 unused workspace deps removed (cxx/dirs/rustc-hash), `get_mut(0)`→`first_mut()`. **CI IS GREEN** (run 52382879184, all 9 jobs) — the first green since the block; before this, every commit since X8 failed the Rust Lint job while the README badge claimed green | `cargo clippy --workspace --all-targets -- -D warnings` |
| release profile | already tuned: `opt-level=3, lto="thin", codegen-units=1, strip=true` | `Cargo.toml [profile.release]` |
| benchmarks | **ONE** in the tree (`services/coauthoring-service/benches/crdt_bench.rs`); no criterion anywhere | `find . -type d -name benches` |
| word wasm bundle | **8,168,268 B** raw; sheet 2,371,589 B | `ls -la apps/web/apps/*/dist/*_bg.wasm` |
| **wasm-opt** | **NOT a win** — binaryen 120 on the shipped bundle: `-O2` **100.1%** (grew), `-O3` 100.3%, `-Os` 100.0%, `-Oz` **98.1%** | `wasm-opt dist/*_bg.wasm -Oz -o out && stat` |
| **compression: gzip** | **gzip -9 = 3,147,456 B = 38.5% of raw (61.5% saved)** | `gzip -9 -c ... \| wc -c` |
| **compression: brotli** | **brotli -q 11 = 2,211,570 B = 27.1% of raw (72.9% saved) — 29.7% FEWER bytes than gzip**, but **19 s to encode** (vs gzip's ~1 s): a BUILD-step concern, never a request-time one. `brotli` is installed on the host | `brotli -q 11 -c ... \| wc -c` |
| **the serving gap** | `tower-http = { features = ["fs"] }` — **no `compression` feature, no `CompressionLayer` anywhere**; the 8 MB wasm ships **uncompressed** | `grep tower-http core/crates/wo-docserver/Cargo.toml` |

### THE FIRST PAINT, MEASURED IN A REAL BROWSER (the number X17 must beat)

Served the shipped ribbon-leptos dist over a local static server and booted it
in headless Chromium with **the house boot check** (`#status` matching
`^(ready|engine)` — the same selector `gate/odt-page.cjs:89` uses; a body-text
regex matches the landing copy and reports a fake 180 ms boot, which is exactly
the trap this measurement dodged). 3 runs each, median:

| serve mode | wasm on the wire | median ms to ready |
|---|---|---|
| **raw (what ships today)** | 8,168,268 B | **648 ms** (622 / 648 / 699) |
| gzip **at request time** (runtime CPU) | 3,139,390 B | **1,635 ms** (1480 / 1635 / 1700) — **2.5x SLOWER** |
| **precompressed** `.wasm.gz` on disk | 3,147,483 B | **246 ms** (216 / 246 / 265) — **2.6x FASTER** |

The trap this exposes: `CompressionLayer` computing gzip per request is a
**2.5x REGRESSION**, because the CPU cost of compressing 8 MB exceeds the wire
saving on a fast local link. The win only exists as **PRECOMPRESSED static
files** served with `Content-Encoding: gzip` + `Vary: Accept-Encoding` — which
is what a build step and nginx/CDN do, and what `tower_http::services::fs`'s
`ServeFile::with_precompressed_fallback` / `preset_compressed` is for.

**The review's headline, from measurement:** the folklore "run wasm-opt for a
30% win" is FALSE for this tree — the bundle is already trunk-release
optimized, and wasm-opt's best level (`-Oz`) buys **1.9%** while risking
semantic drift in a 324k-LOC codebase. The real win is **transport**, and its
form matters: **precompressed gzip is a 2.6x first-paint win (648 -> 246 ms)
and a 61.5% wire saving**, while runtime gzip is a 2.5x LOSS. The server does
neither today (`tower-http` has `features = ["fs"]`, no compression feature,
no `CompressionLayer`). Tune where the measurement points — and measure the
FORM, not just the idea.

## X16 wo-review-audit — the review itself (harness-only, first)

A **measurement campaign**: a comprehensive review artifact, not a refactor.
Produce `census/ledger/review-audit-results.json` + a human-readable
`census/ledger/REVIEW.md`, every figure emitted from a command:

- **dead code** — every `pub fn` with zero callers in the workspace. THE METHOD
  IS PINNED (no choice left to make): `cargo fix --breakage`-style detection is
  NOT the tool; use **rustc's own unused analysis + a callers graph**, in this
  order: (1) `cargo clippy --workspace --all-targets` already names 13 unused
  dependencies — quote them verbatim; (2) for functions, `cargo rustc
  --profile release -- -W unused` per crate plus a repo-wide callers check
  (`rg -n '\b<fn_name>\b' --type rust` across `core/`, `apps/`, `services/`)
  so a `pub fn` whose only hits are its own definition and its tests is DEAD;
  (3) cross-check with the cgc `dead-code` command if the index is built
  (`cgc index` then `cgc dead-code`) — the two must AGREE or the disagreement is
  itself the finding. Name every dead `pub fn` with crate + file:line; a count
  without names does not satisfy this bullet. Also list any of the 39 core
  crates not reachable from a wasm app or a service binary (a crate nothing
  builds is dead weight, not a library).
- **clippy debt** — the 33 warnings triaged: FIX (mechanical, safe), ACCEPT
  (a deliberate pattern), or DEFER (needs care). Counted, not hand-waved.
- **complexity hot spots** — the largest functions/files by LOC with a named
  reason. Method pinned: `git ls-files '*.rs' | xargs wc -l | sort -rn |
  head -40` for FILES; for FUNCTIONS, a per-file scan of `^(pub )?fn ` spans
  (line delta between consecutive `fn` declarations) — the top 20 by span
  length, each with a named reason. Parser/keyword tables are legitimately big;
  a 900-line fn is not.
- **test-health** — the 2,831 tests (measured on `core/crates/*/src/*.rs`;
  re-measure over `core/`, `apps/`, `services/` so the denominator is the whole
  tree and the difference is reported, not hidden): how many land in core vs
  services vs apps; which crates have ZERO tests (named, with their LOC so the
  risk is visible); the roundtrip/parity coverage map.
- **the perf surface, MEASURED** — baseline numbers X17 must beat: word first
  paint (the 8,168,268 B bundle, uncompressed), the wasm-opt level sweep
  (already run above, quoted), and ONE new benchmark of a real hot path
  (`wo-editor-shell::canvas::paint` — the per-frame paint) so X17's tuning has
  a baseline to tune against. Method pinned: a `benches/` target in
  `core/crates/wo-editor-shell` — it is a STANDALONE lib crate (`lib.rs` exists;
  `Cargo.toml` line ~53-60 deliberately `exclude`s it from the workspace, the
  same trick as the ribbon apps) and it hosts `pub fn paint` at
  `src/canvas.rs:91`, so it can carry the bench without joining the workspace
  (`cargo bench --manifest-path core/crates/wo-editor-shell/Cargo.toml`). Use the
  SAME harness as that existing bench (match its style; do NOT add criterion — no
  dependency is introduced by this track). It must emit one number per run
  (ns/op or frames/s), run in CI-less fashion, and be reproducible: same command,
  same shape, quoted in X17's before/after.

Floor: the artifact emits, every number carries its command, REVIEW.md states
the dead-code list by name, and a `paint` benchmark exists and runs. Zero
invented numbers, zero code changed (a review does not refactor).

## X17 wo-review-tune — the tuning, gated on the measurement (server)

Only what X16's numbers justify, each with a before/after in the artifact:

1. **Transport compression — PRECOMPRESSED ONLY (the measured 2.6x).** The
   form is pinned by measurement: **runtime `CompressionLayer` is FORBIDDEN** —
   it measured 1,635 ms vs raw 648 ms, a **2.5x REGRESSION** (compressing 8 MB
   per request costs more CPU than the wire saves on a fast link). What ships:
   the build emits `<name>.wasm.gz` AND `<name>.wasm.br` beside each bundle
   (BOTH measured: gz 38.5%, br 27.1% — br is 29.7% fewer bytes, so serve br
   when the client offers it and gz as the fallback; the 19 s br encode belongs
   in the build step, never in a request), and `wo-docserver` serves the
   precompressed file with
   `Content-Encoding: gzip` + `Vary: Accept-Encoding` when the client offers it,
   falling back to the raw bytes otherwise (`ServeFile::with_precompressed_*` or
   the explicit-suffix approach in `static_files.rs`/`editor_serve.rs` —
   whichever the existing cache-aware handler can carry). The hashed bundle names
   make this safe: a new build is a new filename, so a stale `.gz` can never be
   served for a new bundle. `Content-Encoding` + `Vary` + the cache headers in
   `editor_serve.rs` must stay coherent, and a client that does NOT offer gzip
   gets byte-identical raw content.
2. **The 13 unused dependencies** — removed from the manifests clippy named,
   `cargo build --workspace` green after each removal group.
3. **The mechanical clippy fixes — ALREADY LANDED 2026-12-28** (fmt + the fix
   class + OpenField + 3 unused deps + get_first; CI green at 7403faa62). X17
   must NOT redo it: verify CI is still green at its base and record that, then
   spend its lint budget on what REMAINS — the unused-dep notices in the
   *service* manifests that clippy raises for non-default feature builds
   (identity-service `openidconnect` is optional behind `oidc`, which main.rs
   uses 31x — a FALSE positive, do NOT remove it; record that instead). The
   ACCEPT/DEFER triage from X16 is recorded, not silently "fixed".
4. **`wo-editor-shell::canvas::paint`** — profile it against X16's bench; tune
   only what the profile shows (allocations per frame, redundant passes).
   **No wasm-opt in the pipeline** — the measurement says it buys 1.9% and
   risks drift; if X17 disagrees it must re-run the sweep and quote it.

Floor: **CI green at the campaign's base** (`gh run list --workflow ci.yml`
conclusion success — it is green as of 7403faa62, so a red base is a REGRESSION
to record, not to inherit); the served bundle is **<= 45% of the raw size** over gzip (measured
38.5%, 3,147,483 / 8,168,268 = 38.5% — the floor is the measurement minus
margin, not a hope); a real browser request returns the wasm compressed and a
non-offering client gets raw bytes; **AND the house boot check on the served
dist reaches ready in <= 450 ms median over 3 runs** (the measured precompressed
baseline is 246 ms, raw is 648 ms — the floor sits between them, so a runtime
gzip regression CANNOT pass); the build emits the `.gz` beside the bundle and a
stale `.gz` is never served for a renamed bundle;
`cargo clippy --workspace --all-targets` warning count **<= 20** (from 33);
all 2,831 tests still pass; the `paint` bench does not regress (it may improve);
the six-editor parity sweep stays at TOTAL gaps <= 4 (X11's number — tuning may
not cost a single parity gap).

## X18 wo-review-ledger — the review lands (harness-only, last)

Record the outcome honestly: the dead-code list (removed vs accepted vs
deferred, by name), the clippy delta (33 -> N, each remaining warning with its
reason), the measured before/after for compression and paint, and the v1.0.0
note — what this track changed and what it deliberately did NOT (wasm-opt,
hand-refactors, "for later" abstractions). Regenerate the ledger + GATES; the
invariants hold (544 rows, L1 0, totals == scan).

Floor: REVIEW.md + review-audit-results.json committed and regenerated from
the post-tuning state; the dead-code names are each dispositioned; the clippy
delta is quoted from a fresh run; no row re-tiered by hand.

## The execution order (dependency-true)

Everything runs. Nothing is skipped, nothing is left "for later".

```
X11 complete-gate (DONE)
   ├─→ X12 ribbon-height    (owner: the +26px drift)
   ├─→ X13 roundtrip-honest (owner: 3 named regressions + the runner's default)
   ├─→ X14 depth-walkers    (owner: leptos-native word + bounded slide/pdf)
   └─→ X16 review-audit ─→ X17 review-tune ─→ X18 review-ledger   (review track)
                     all seven ─→ X15 v1-readiness ─→ v1.0.0
```

The wo-autodev queue is the authority and it is exactly the owner track
(X12, X13, X14) then the review track (X16, X17, X18) then **X15 last**:
`wo-ribbon-height, wo-roundtrip-honest, wo-depth-walkers, wo-review-audit,
wo-review-tune, wo-review-ledger, wo-v1-readiness`.

Why X15 is last and not skipped: it re-emits the whole audit from the merged
HEAD, so it must run AFTER both tracks to report their results — a verdict that
pre-dated the review would quote stale numbers. X16 is measurement-first and
blocks X17 (tuning without a baseline is guesswork); X17 blocks X18. The owner
and review tracks are independent of each other, so their relative order is free
— the queue runs them serially because af's `max_parallel=1` and every task
here touches the same two repos.

No open choices remain in this plan: X16's dead-code method is pinned (below),
X17's floors are the measurements minus margin, X18's dispositions are the
output of X16's list. A campaign that finds its floor unsatisfiable records a
FINDING (the audit's rule) — it does not skip, loosen, or re-tier.

---

# The residual track — what the measures found and no campaign covered (X19–X21)

Added 2026-12-28 after the review track was planned. Every candidate below was
MEASURED first; anything that turned out not to be a real gap was dropped (and
the drop is recorded — that is the point of measuring before queueing).

## Candidate review — what was checked and REJECTED (so nobody re-proposes it)

| candidate | verdict | the measurement that settled it |
|---|---|---|
| remove the retired React apps from the tree | **REJECTED — nothing to remove** | `git ls-files apps/web/apps/*-react` = **0 files**; AGENTS.md:5 records the removal 2026-11-27. The 68 MB `documenteditor-react` dir on disk is UNTRACKED build residue, not repo content — a `git clean` question, not a campaign |
| CI is red / lint debt | **REJECTED — already paid, by hand, today** | the fmt+clippy debt is fixed (commits d259c1f39, 16fad113d, 7403faa62); CI run 52382879184 = **success, all 9 jobs**. What remains is the GATE GAP, which X21 below owns |
| wasm-opt the bundle | **REJECTED** | measured: `-Oz` 98.1% (1.9%), `-O2` 100.1% (grew). The bundle is already trunk-release tuned |
| runtime CompressionLayer | **REJECTED** | measured 1635 ms vs raw 648 ms — a 2.5x REGRESSION. Precompressed only (X17 owns it) |
| close the 4 named parity gaps as one campaign | **DEFERRED to the owner** | the gaps are `insertTable` (sheet), `formatPainter` + `insertIcons` (presentation), `toggleEditorMode` (visio — the port has no flowchart engine). Each needs a PRODUCT decision (build the object model? port the paint? build a flowchart engine?), not a coding task. Queueing them would buy fake progress |
| staging deploy proof | **NOT QUEUEABLE from here** | the staging host is unreachable from this machine (`curl` → 000); prod IS reachable and verified serving the leptos bundle (`/word/` returns `_bg.wasm` + ribbon markers). A campaign cannot prove an unreachable surface — it would have to fake the artifact |

## X19 wo-brotli-serve — finish the compression win (server, small)

X17 ships gzip (measured 38.5% of raw). **brotli is measured and better:
2,211,570 B = 27.1% of raw — 29.7% fewer bytes than gzip**, at the cost of a
**19 s encode** (vs gzip's ~1 s), so it belongs in the BUILD step and the
server's content negotiation, never in a request path.

The work: the build emits `.wasm.br` beside `.wasm.gz`; `wo-docserver` negotiates
`br` > `gzip` > identity on `Accept-Encoding`, sets `Content-Encoding` + `Vary:
Accept-Encoding`, and falls back correctly. Keep X17's floors and add br's.

Floor: a brotli-offering client receives br at **<= 30% of raw** (measured
27.1%); a gzip-only client still gets gz (<= 45%); an identity client gets
byte-identical raw; the house boot check stays **<= 450 ms median**; CI stays
green (fmt + `clippy -D warnings`); the six-editor parity TOTAL gaps stay <= 4.

## X20 wo-cold-cache-paint — the number nobody has measured (server+harness)

X17's 246 ms baseline was measured with a **warm browser profile**. The number
that decides a real user's first impression is the **cold** one: no HTTP cache,
no compiled-wasm cache, first navigation. That has never been measured here.

The work: a cold-cache first-paint harness — a fresh Playwright context per run
(`browser.newContext()` with an empty storage state, `--disable-http-cache`,
response interception asserting zero cache hits), 5 runs, median AND p90, for
each of raw / gz / br. Then a **budget**: a committed
`census/ledger/bundle-budget.json` carrying the byte sizes (raw, gz, br) and the
three boot timings per app, so any future change that regresses the bundle is
caught by a number instead of a complaint.

Floor: cold-cache medians recorded for all three encodings on the word app (and
at least one non-word app to prove the harness generalises); the budget file
committed; the harness re-runs green. If cold-vs-warm turns out to be within
noise, that IS the finding — recorded with the numbers.

## X21 wo-ci-gate — close the gate gap that let CI rot (harness, small)

The root cause of a red CI for a whole completion block: **no af gate ran
`cargo fmt --check` or `clippy -D warnings`**. Every gate ran `cargo test
--lib`, which passes on unformatted, lint-broken code. It cost a human an
afternoon and a false green badge.

The work: a shared house gate script (`census/ledger/ci-gate.sh`, or the
parity-common convention) running `cargo fmt --all --check` + `cargo clippy
--workspace --all-targets -- -D warnings` (CI-EXACT, with `-D warnings` — the
local toolchain is OLDER than CI's, so a locally-clean clippy does NOT prove
CI-clean: `clippy::get_first` fired only in CI) + `gh run list --workflow
ci.yml --limit 1` conclusion == success. Wire it into the census so X15-style
audits and every future campaign can call it, and document it in GATES.md with
the red-CI incident as the reason.

Floor: the script exists, runs green on merged HEAD, and FAILS on a deliberately
unformatted temp file (a gate that cannot fail is not a gate); GATES.md names
the incident.

## The execution order (dependency-true)

```
X17 review-tune ─→ X19 brotli-serve ─→ X20 cold-cache-paint ─┐
                                                             ├─→ X15 v1-readiness (LAST)
X21 ci-gate (independent, can run any time) ─────────────────┘
```

X19 follows X17 (it extends X17's compression work). X20 follows X19 (it
measures what X19 ships, cold). X21 is independent — it guards CI, it does not
touch the bundle — and SHOULD run early so every later campaign inherits the
gate. X15 stays last: it re-emits the audit, so it must see every track.

## What is deliberately NOT queued (and why — the honest list)

- **the 4 named parity gaps** — product decisions, not code tasks (above).
- **staging proof** — the surface is unreachable from here; faking it is worse
  than leaving it named.
- **the 68 MB untracked React residue** — `git clean`, not a campaign.
- **more campaigns for their own sake** — the roadmap's value is that every
  queue entry has a measured floor. When the measures run out, the queue should
  be EMPTY and the verdict should say so.

---

# The release track — what v1.0.0 actually requires (X22–X24)

Added 2026-12-28 after the residual track. The review track optimises the code;
this track asks the question nobody has measured: **is this releasable at all?**
Three findings, all measured, all currently blocking a tag.

## Finding 1 — the `v1.0.0` tag is a LIE (measured, must be fixed or moved)

```
$ git log -1 --format='%ci %s' v1.0.0
2026-12-06 22:29:37 +0100 fix(ci): release.yml — install libxmlsec for samael, ...
$ git rev-list --count v1.0.0..main
540
```

A tag named **v1.0.0 exists**, on `main`'s history, **540 commits behind HEAD**,
dated 2026-12-06 — 22 days BEFORE the completion block began, when the ledger
still had L1 rows and the ODT keep-rate was unmeasured. Meanwhile
`Cargo.toml` says `version = "0.1.0"` and `CHANGELOG.md` exists with no v1
entry. So the repository currently claims, by tag, that v1.0.0 shipped — and
that claim points at a pre-completion commit.

This is the roadmap's own honesty rule applied to the release itself: **a tag
that does not mean what it says is a finding**. Three honest resolutions, and
X22 picks one with the evidence:
- move/delete the stale tag (it marks nothing that ships today), or
- re-tag at the audited HEAD once X23/X24 are green, or
- keep it and rename it to what it is (`v0.x`), documented in CHANGELOG.
Whatever X22 chooses, the CHANGELOG must gain an entry saying so — a silent
re-tag is the same lie with better paperwork.

## Finding 2 — 5 open Rust vulnerabilities, failing weekly for 3+ weeks (measured)

`.github/workflows/security.yml` (weekly, Monday 06:00 UTC) has **failed on
every recent run** (2026-12-15, 12-21, 12-28 — `gh run list`). The failure is
real, not infra: **`error: 5 vulnerabilities found!` plus 9 allowed warnings.**
The five (from the 12-28 run's log):

| crate | version | advisory | title |
|---|---|---|---|
| curve25519-dalek | 5.0.0 | RUSTSEC-2026-0620 | Scalar Multiplication Arithmetic Bug in AVX-512 Backend |
| serde_json | 1.0.149 | RUSTSEC-2026-0650 | Parsing Value from untrusted input can overflow stack |
| serde_json | 1.0.149 | RUSTSEC-2026-0659 | Deserialization of `bool` in a map key can produce non-UTF-8 error message |
| serde_json | 1.0.149 | RUSTSEC-2026-0649 | Deserializing RawValue from Map skips JSON validation |
| url | 2.5.8 | RUSTSEC-2026-0592 | Stack overflow in `Url::origin()` on nested `blob:` URLs |

Plus 9 `unmaintained` warnings (chrono, rustybuzz, ttf-parser x2, …). A doc
server that parses untrusted OOXML/ODT and speaks WOPI is exactly the surface
these advisories describe (stack overflow on untrusted input, crypto
arithmetic bug). **A v1.0.0 tag over 5 open advisories is not a release.**

## Finding 3 — the security surface has 4 tests (measured)

The auth/WOPI surface: `wo-docserver/src/auth.rs` (291 lines, **4 tests**),
`wopi.rs` (1,824 lines), `identity-service/src/main.rs` (1,792),
`api-gateway/src/main.rs` (697) — 4,604 lines of authentication and
authorization with 4 tests in the auth module. Nothing in any campaign has ever
audited it; the ledger's 544 rows are FEATURES, not security properties.

## X22 wo-release-honest — fix the tag lie + the changelog (small, first)

Delete or move the stale `v1.0.0` tag with the evidence above quoted, and make
CHANGELOG.md say what the repo's version actually is (`Cargo.toml` 0.1.0) and
what v1.0.0 will require (X23's advisories closed, X24's audit green). No new
tag until X23/X24 land — a tag is a promise, and this track exists because the
last one was broken.

Floor: the stale tag is gone or renamed AND CHANGELOG.md documents the change
with the 540-commit gap quoted; `Cargo.toml` version and the CHANGELOG agree;
`git tag -l` no longer claims a v1.0.0 that does not exist. Zero invented
release notes.

## X23 wo-dep-advisories — contain the 5 vulnerabilities (server, the real work)

**MEASURED 2026-12-28 — the floor is CONTAINMENT, not elimination.**
`cargo audit --json` says every one of the five advisories has
**`NO FIX YET`** (no patched release exists upstream):

| crate | version | advisory | upstream fix |
|---|---|---|---|
| curve25519-dalek | 5.0.0 | RUSTSEC-2026-0620 (AVX-512 scalar-mul bug) | **none available** |
| serde_json | 1.0.149 | RUSTSEC-2026-0650 / 0659 / 0649 | **none available** |
| url | 2.5.8 | RUSTSEC-2026-0592 (nested `blob:` stack overflow) | **none available** |

So "bump until 0 vulnerabilities" is an IMPOSSIBLE floor, and a campaign that
promised it would either fail forever or fake it. The honest goal, and the
reachability measurement that makes it concrete:

- `curve25519-dalek` reaches ONLY through `ed25519-dalek -> openidconnect ->
  identity-service` (the optional `oidc` feature) — a SERVER-only path, absent
  from the wasm bundle.
- `url` reaches only `identity-service` (and its `ldap3`/`oauth2` deps) — again
  server-only.
- `serde_json` is workspace-wide (12+ crates) and IS in the wasm bundle, where a
  stack overflow on untrusted input actually bites a browser.

THE WORK, in that order of value: (1) prove reachability per advisory (the
`cargo tree -i` evidence above is the starting point, extended to the core and
wasm workspaces); (2) for each advisory that IS reachable in the shipped wasm
bundle, contain it — bound the untrusted-input path (depth/size limits before
the parser), or pin/vendor a safe fork where one exists; (3) for the server-only
ones, record the exposure with its reverse-dependency evidence and the
`cargo-audit` allow entry carrying the RUSTSEC ID + the reason + the reachability
proof (the audit's own `allowed warnings` mechanism is the honest home for "no
upstream fix exists"); (4) the 10 `unmaintained`/`yanked` warnings get the same
treatment — allow-with-reason or bump.

Floor: **every one of the 5 advisories is dispositioned** — contained in code
(with a test proving the bound) or allowed WITH its RUSTSEC ID, reason and
reachability evidence — and `cargo audit` exits clean under that disposition;
`cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --
-D warnings` = 0 errors (CI green, as of a213e8149); all workspace lib tests
pass; the wasm bundle still builds. An advisory left genuinely open is a
recorded FINDING in the CHANGELOG and X15's verdict — never a silent ignore.

The work is dependency surgery on a 324k-LOC tree: `serde_json` (3 advisories)
and `url` are transitive-heavy; `curve25519-dalek` reaches through the crypto
stack. Every bump must keep the tree green: `cargo build --workspace`,
`cargo test --workspace --lib`, `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings` (CI's exact pair — CI
must stay green; it is green as of 2e0832314), and the six-editor parity TOTAL
gaps <= 4.

Floor: `cargo audit` = **0 vulnerabilities** (the 9 warnings are each either
fixed or explicitly allowed with a reason); CI green; all workspace lib tests
pass; the WASM builds still produce a bundle (the wasm surface is where
serde_json/url stack overflows actually bite a browser). An advisory with no
available fix is a recorded FINDING with the advisory ID and the reason — not a
silenced ignore.

## X24 wo-auth-audit — the security surface, measured for the first time (server)

Not a rewrite: an AUDIT with tests proving the properties it claims. For the
4,604-line auth/WOPI surface (`auth.rs`, `wopi.rs`, `identity-service`,
`api-gateway`), enumerate the properties that matter and pin each with a test:
authentication required on every mutating route, token validation (signature,
expiry, audience, algorithm — and that `none`/alg-confusion is REJECTED), WOPI
lock/discovery correctness, path traversal in the file-serving legs, and the
identity-service's session handling. Where a property already holds, the test
proves it; where it does not, the test FAILS and the finding is recorded (the
audit's rule) — do not fix-and-forget, do not skip.

Floor: at least one test per enumerated property, all PASSING or each failure
named as a finding; `cargo audit` still 0 vulnerabilities (X23's floor holds);
CI green; the property list is committed (it is the artifact a future reviewer
reads). Zero properties left unnamed.

## The execution order (dependency-true)

```
X22 release-honest (tag lie + changelog)  ─┐
X23 dep-advisories (5 CVEs)               ─┼─→ X15 v1-readiness (LAST) ─→ a REAL v1.0.0 tag
X24 auth-audit (4,604 lines, 4 tests)     ─┘
```

X22 can land immediately (it removes a false claim). X23 and X24 are
independent of each other (dependency surgery vs test-writing) but both must
land before X15 re-emits the audit and before any tag is cut. X24 may surface
findings that need product decisions — those are recorded, not fixed silently,
and X15's verdict names them.

## The deployment ground truth (measured 2026-12-29, saturation pass)

Auditing how the live demo actually deploys found **three more facts** that
hone this track further — one of them is a live breakage:

1. **`wo-website` deploys by bind-mount.** The live nginx container
   (`wo-website-web-1`) bind-mounts `/home/weiss/git/wo-website/demo` read-only
   — so **X33/X34's edits are already LIVE** the moment they hit that directory
   (verified: the container serves the rebuilt page; a direct hit on the
   container IP shows 24 `ribbon-leptos` mentions).
2. **The public edge is stale on purpose-ish.** `world-office.graphwiz.ai` is
   served by traefik (host network) → an nginx whose `last-modified` is
   **Dec 26** and whose content-length is the OLD file (8,967 B vs 34,546 B).
   The edge is NOT serving the rebuilt page even though the origin container
   has it — the edge chain (traefik → upstream) needs investigating in X35;
   the container-side serving is proven.
3. **A 5-minute timer is failing and failing loudly:**
   `wo-worddom-deploy.timer` → `wo-worddom-deploy.service` **fails every 5
   minutes with "no such branch: leptos-port"** — it deploys `word-dom` from
   the branch that the 2026-12-29 branch cleanup deleted. This is a direct
   casualty of that cleanup, discovered only by hunting the deployment chain.
   It must be re-pointed at `main` (or retired if word-dom staging is now the
   demo rig's job).

## X36-addendum: fix the failing timer (small, immediate)

`systemctl --user edit wo-worddom-deploy.service`: re-point
`WO_DEMO_SRC`/`WO_DEMO_BRANCH` at `main` (or disable the timer and fold
word-dom staging into the demo rig's build). Then
`systemctl --user start wo-worddom-deploy.service` must succeed. Until fixed,
every 5 minutes produces a failed unit — and the failure log has been spamming
since the branch deletion.

## X35-honed: verify the EDGE serves what the origin serves

X35's scope grows one step: after wiring the demo stack, verify **the public
URL** serves the rebuilt page (grep `ribbon-leptos` through
`https://world-office.graphwiz.ai/demo/` — currently 0), not just the origin
container. The traefik→nginx chain for `world-office.graphwiz.ai` is the thing
to trace (the domain is NOT in traefik's static `routers.yml` — it is routed
somewhere else; find where, or the demo rebuild stays invisible to users).

**DONE — X35 verified the EDGE serves the rebuilt page (2026-12-29).** The
saturation pass's staleness is gone: `https://world-office.graphwiz.ai/demo/`
answers 200 with `content-length: 34546` (the rebuilt file, not the old
8,967 B), `last-modified: Tue, 29 Dec 2026 12:54:28 GMT`, and **24
`ribbon-leptos` mentions** in the served body (was 0). The edge is no longer
stale; whatever chain the saturation pass could not trace is now serving what
the origin bind-mount serves. Carried findings, recorded not silenced:
(1) `wo-worddom-deploy.timer` still fails every 5 minutes (no such branch
`leptos-port`) — X36's fix; (2) the live pane's upstream `api.js` md5 drifted
within a day (595e8801… at page creation → c35a0bb3… on re-fetch), the reason
the demo never presents the live pane as evidence; (3) the wo-website `demo/`
tree still carries uncommitted X33/X34 changes (live by bind-mount, but
uncommitted in that repo); (4) the OO golden ages (capturedAt 2026-11-27 —
32 days at the bake), a re-capture stays the ops follow-up. Both READMEs (the
wo-website repo's and the server's, incl. `deploy/demo/README.md`) now carry
the same truth: every figure with its artifact path, and the does-NOT-prove
list matching the census's own findings.

## What this track deliberately does NOT do

- **No tag until the evidence exists.** X15's verdict + X23's clean audit +
  X24's property list are the precondition; a tag before that repeats the
  2026-12-06 mistake.
- **No security rewrite.** The audit proves properties; a rewrite is a
  different campaign with a different owner.
- **No silenced advisories.** An unfixed advisory is named in the CHANGELOG and
  the verdict, not `ignored` into green.

---

# The security track — X24's findings are LIVE holes, not notes (X25–X26)

Added 2026-12-29 after auditing the overnight campaigns. X24-AUDIT did exactly
what it was scoped to do: it enumerated the properties, pinned them with tests,
and **recorded five findings instead of hiding them**. Auditing those five
findings changed the plan: two of them are not "properties that do not hold" —
they are **exploitable holes in the shipped server**.

## X24-F4 / X24-F5 — arbitrary file read, VERIFIED (measured by X24, quoted here)

From `docs/auth-wopi-security-properties.md` (X24's own words):

> **X24-F4 (route `/dictionaries/{*path}`)** — the `..` guard exists but the
> `Path::join` is not canonicalized. A percent-encoded absolute target makes
> `join` DISCARD the dictionaries root: `GET /dictionaries/%2fetc%2fhosts`
> serves `/etc/hosts` with **200** and the exact file bytes (measured). No
> `canonicalize`/`starts_with(root)` containment anywhere in the leg.

> **X24-F5** — the same on the editor-asset legs.

Verified by me 2026-12-29: the route is REAL and registered —
`core/crates/wo-docserver/src/lib.rs:374` `.route("/dictionaries/{*path}",
get(serve_dictionary))`. The P4.1 test proves `..` is blocked (raw, encoded,
embedded) and P4.4 proves the UI fallback neutralizes absolute targets — so the
codebase KNOWS how to do this correctly in one leg and does not in these two.
That makes the fix mechanical and the regression test already written (X24's
finding tests fail today; they must pass after).

**X25 wo-traversal-fix — close F4/F5 (server, URGENT, first in the queue).**
Canonicalize + `starts_with(root)` containment on both legs (the P4.4 pattern
is the house template), keep X24's `..` tests green, and flip the two finding
tests from FAIL to PASS. A finding test that cannot pass is the proof.

Floor: `GET /dictionaries/%2fetc%2fhosts` and the editor-asset equivalent no
longer serve the file (403/404); X24's P4.1/P4.4 `..` tests still pass;
`auth_audit::p4_finding_*` tests now PASS (they are the regression proof —
leaving them failing would be leaving the hole open); `cargo fmt --all --check`
clean; `cargo clippy --workspace --all-targets -- -D warnings` = 0 errors;
all workspace lib tests pass; CI green; `cargo audit` stays at 0
vulnerabilities.

**DONE — X25-TRAVERSAL closed F4/F5 (2026-12-29).** Canonicalize +
`starts_with(root)` containment (`editor_serve::contained_under`) now guards
both legs after the join: resolved-outside ⇒ 403, missing ⇒ 404. The two
X24 finding pins were renamed-in-place to containment proofs —
`p4_dictionary_absolute_targets_are_contained_in_the_root` and
`p4_editor_assets_absolute_targets_are_contained_in_the_ui_root` — and both
were verified to FAIL while the pre-fix handler was in place (the escape file
came back 200 with its exact bytes) and PASS after. P4.1/P4.4 stay green; the
ledger (`docs/auth-wopi-security-properties.md`) flips P4.2/P4.3 to HOLDS.

## X24-F1 / F2 / F3 — the remaining three findings (server, second)

- **F2 (WOPI token `iss`)** — `Claims` (wopi.rs) has no issuer field, so a
  token minted for one purpose is accepted where another is expected.
- **F1 / F3 (auth gate coverage)** — every mutating `/api/*` route rejects an
  unauthenticated caller (all 23, walked), but the two **non-`/api` legs**
  (`/hosting/wopi/{*path}` and one more, named in the doc) are outside the
  gate's prefix and answer differently.

These are real but narrower than F4/F5: F2 is a token-scope weakness (a valid
token, wrong context) and F1/F3 are gate-coverage gaps on two named routes.
Fix them or, where a fix requires a product decision (e.g. what issuer the
WOPI provider should mint), record the decision needed — do NOT silence the
finding test.

Floor: each of F1/F2/F3 either CLOSED (its finding test passes) or recorded
with the exact product decision it needs; no finding test deleted or weakened;
the same CI/test/audit floors as X25.

## X27 wo-security-ledger — the findings become LEDGER rows (harness, third)

**The gap the audit found:** the five X24 findings have **NO ledger row** —
`jq '[.features[] | select(.feature|test("X24-F"))] | length'` = **0**. They
are documented in `docs/auth-wopi-security-properties.md` and pinned by tests,
but the ledger (the thing every audit re-emits and every verdict quotes) does
not know they exist. A finding that is not in the ledger is a finding that
disappears at the next re-tier.

The work: add the security rows to the ledger (the build.py merge tuple and
coverage-check APPS conventions, as CM-PDF-VISIO and X7 did), one row per
property class with its verdict (HOLDS / FINDING-closed / FINDING-open), the
evidence tag, and the level rules applied honestly — a closed hole is not an
L3 feature, it is a security property with its proof. Regenerate, keep the
guards green, and make X15's re-emit able to quote them.

Floor: every X24 property class has a ledger row with its verdict and evidence;
row count grows by exactly the security rows (no drift); build.py,
coverage-check, test-no-parked and stale-evidence all green; totals == scan.

## The execution order (dependency-true)

```
X25 wo-traversal-fix (F4/F5 — URGENT) ─→ X26 wo-auth-gaps (F1/F2/F3) ─→ X27 wo-security-ledger ─┐
                                                                                                  ├─→ X15 v1-readiness re-emits
X15 (currently running) ──────────────────────────────────────────────────────────────────────────┘
```

X25 is first and urgent: an unauthenticated arbitrary-file-read on a registered
route is a CVE, not a backlog item. X26 follows (same surface, narrower
findings). X27 lands the whole security tier in the ledger so the next audit
cannot forget it. X15 re-emits last — it is running now and will need a
re-run after these land (that is normal: an audit measures the HEAD it runs
on).

## What this track does NOT do

- **No new scan tooling.** X24's property ledger + finding tests are the
  detection; they already work (they found this).
- **No silent closure.** Every finding is closed by its own test turning green,
  or recorded with the decision it needs.
- **No ledger cosmetics.** The security rows carry verdicts and evidence, not
  a level bump for appearance.

---

# The dependency-hygiene track — what the audits did NOT cover (X28–X29)

Added 2026-12-29 on the fly, while X25 was running. Two measurements turned up
gaps that no campaign has covered, and one honest justification that deserves
to be recorded rather than re-litigated.

## Measured findings

| finding | measurement | status |
|---|---|---|
| **wo-test-harness has 4 open dependabot alerts** | `gh api .../dependabot/alerts?state=open`: **1 critical + 1 high + 2 moderate** — `zip <= 9.0.4` (critical), `zip >= 1.3.0` and `zip >= 0.6.0` (high), `rsa < 0.10.0` (medium) | NEVER AUDITED. X23 covered the *server*; the harness is a Rust workspace of its own (`conformance`, `conformance-docx`, `sheet-oracle/engine`) and nobody has run an audit on it |
| the harness's vulnerable `zip` is TRANSITIVE | `cargo tree -i zip@2.6.1`: pulled by `wo-docx-renderer`, `wo-odf`, `wo-office-utils`, `wo-ooxml` — all vendored from the server's `main` at `7cd8ec36` | so the harness inherits the server's pin; fixing one may fix both, but they must be verified SEPARATELY |
| the harness's `rsa` | `rsa 0.9.10 <- jsonwebtoken 10.4.0 <- wo-conformance` | a direct dep of the conformance crate |
| **the SERVER pins `zip = "2"` (resolves 2.4.2)** — the vulnerable range | `Cargo.toml:99`; `cargo tree -i zip` = 2.4.2 | **already dispositioned by X23, honestly** — see below |

## X23's zip allow-list is HONEST — recorded so nobody "fixes" it wrongly

`.cargo/audit.toml` allows the zip extract-family advisories
(RUSTSEC-2026-0367/0368/0369/0429 + one more) with this reasoning, verbatim:

> zip 2.4.2 extract()-family advisories. Codebase never calls
> `ZipArchive::extract` / `ZipStreamReader::extract` (grep-verified); wo-*
> crates only read entries via `by_name`/`by_index` into memory.
> Remove when the zip 2 -> 9 migration lands.

**I verified the premise 2026-12-29:** `grep -rn 'ZipArchive::extract\|\.extract(' `
across wo-docx-renderer, wo-epub and wo-docserver returns **nothing** — the
codebase genuinely never extracts to disk, so an extract-path traversal cannot
reach it. The allow is correct. What is NOT correct is leaving it implicit:
an allow-list entry with a *verifiable* premise is a control, and the
verification must be re-run when the premise can change (someone adds an
`extract()` call). That is X28's job.

## X28 wo-harness-audit — audit the harness (the repo nobody scanned)

The harness has never had a dependency audit. Run `cargo audit` on the harness
workspace, disposition every finding the same way X23 did (fix, or allow with
the RUSTSEC ID + reason + a VERIFIABLE premise), and clear the 4 dependabot
alerts (2 of which are the critical/high `zip` ones).

The zip/rsa situation: `zip` is transitive from the server's vendored crates,
`rsa` is direct (`jsonwebtoken` in `wo-conformance`). A bump may be blocked by
the vendored pin — if so, that is a finding naming the vendored crate and the
commit it came from (`7cd8ec36`), not a silent allow.

Floor: `cargo audit` on the harness workspace exits clean (fixed or
allowed-with-evidence); the 4 dependabot alerts are closed or dispositioned
with the same evidence standard; `cargo build --workspace` and
`cargo test --workspace` stay green; the allow entries carry a premise that a
future reader can RE-RUN (a grep command, not a claim).

## X29 wo-allow-premise-guard — the allow-lists must be re-verified, not trusted

X23's allow-list is correct TODAY. It becomes wrong the day someone calls
`ZipArchive::extract()` — and nothing would notice. The harness's census is
exactly the place to notice: a probe that greps the server tree for the
forbidden call and fails if it appears turns every allow's premise into a
tested control.

The work: for each allow entry in the server's `.cargo/audit.toml` and the
harness's (once X28 lands), a census probe asserting its premise still holds —
for the zip family: **no `ZipArchive::extract` / `ZipStreamReader::extract`
call anywhere in the server tree**; for any other allow: its own stated
premise, expressed as a checkable command. Wire it into the census so X15-style
audits run it, and record in GATES.md that an allow without a probe is a
time-limited waiver.

Floor: every allow entry has a probe; each probe PASSES today (the premises
were verified by hand 2026-12-29); a deliberately-added `extract()` call in a
scratch copy makes its probe FAIL (the negative test — a probe that cannot
fail is not a probe); the census runs green.

## The execution order (dependency-true)

```
X25 wo-traversal-fix (running) ─→ X26 wo-auth-gaps ─→ X27 wo-security-ledger ─┐
                                                                              ├─→ X15 re-emits
X28 wo-harness-audit ─→ X29 wo-allow-premise-guard ───────────────────────────┘
```

X28/X29 are independent of the security track (different repo, different
surface) but both must land before the next audit re-emit, because an audit
that reports "0 vulnerabilities" while a critical dependabot alert sits open
on a sibling repo is reporting on half the tree.

## The standing rule this track adds

**An allow-list entry is a control, not a conclusion.** Every waiver carries
(i) the advisory ID, (ii) the reason, (iii) a premise a future reader can
RE-RUN as a command, and (iv) a probe that fails when the premise breaks.
X23 satisfied (i)–(iii) by hand; X29 makes (iv) permanent.

---

# The operations track — closing X15's owner items that ARE automatable (X30–X32)

Added 2026-12-29 on the fly. X15's verdict named four OWNER items. Auditing
them: **two are already automated, one is correctly not automatable, and one is
a real gap with a sub-gap nobody had noticed.** This track takes the automatable
half and records the rest honestly.

## The four owner items, measured

| X15's owner item | measurement | verdict |
|---|---|---|
| **1. Deploy freshness** — prod runs dist `fa1d3a44` (2026-12-26), predating both X6 flip carriers; `PROD-FLIP-STALE ×3` (page.a3, page.custom-margins, page.us-letter) | prod IS reachable from this host (`https://editor.cloud.graphwiz.ai/word/` → **200**), so the staleness is *verifiable*, not hearsay. `scripts/deploy-legion.sh` exists (stages all six wasm editors, builds the docserver image, recreates the compose containers, verifies the live endpoints) — but it has **no dry-run** and no confirmation gate, and it recreates production containers | **X30 — automatable, but only with a safe path first** |
| **2. Mirror sync** at release time | **already automated**: the watchdog's `complete_campaign` calls `sync_mirrors()` on every campaign completion, and `scripts/push-mirrors.sh` retries Codeberg 8×15s with GitHub as the source of truth | **NOTHING TO QUEUE** — recorded so nobody re-queues it |
| **3. The 37-row L4-deferred ODT set** | measured: the ledger carries exactly **57 L3 + 37 L4** rows tagged `wo-odt-serde`, and `knowledge/ODT-PLANE.md` names **97 table rows** — the register IS per-row, not bucketed | **NOTHING TO QUEUE** — the deferrals are already named; reopening one is a scoped campaign, not roadmap drift |
| **4. Phase 4 (Android / desktop)** | deferred by the 2026-12-06 cloud-focus directive | **NOT QUEUEABLE** — a directive, not a finding |

## The sub-gap nobody had noticed: there is NO ROLLBACK

`ls scripts/*rollback* scripts/*revert*` → **nothing**. `release-checklist.md`
(117 lines, 32 items) mentions rollback **zero times**. So the deploy path can
move production forward and has no documented way back — which is precisely the
condition that makes an un-dry-runnable deploy script dangerous.

**X31 wo-rollback-path — the way back (server, small).** A
`scripts/rollback-legion.sh` (or a documented section of the deploy script)
that returns production to the PREVIOUS staged bundle: the deploy script already
stages to `/tmp/editor-ui-$SHA` and swaps a symlink rather than writing through
it, so the rollback primitive is the symlink — but it must be tested, timed,
and written down. Plus the rollback section `release-checklist.md` is missing.

Floor: a rollback script exists and its mechanism is proven (the staged
directory + symlink swap, verified against a test deploy or a dry-run mode);
`release-checklist.md` gains a rollback section naming the commands, the
expected duration and the verification step; the deploy script documents how to
reach it. No production container is touched by authoring this.

## X30 wo-deploy-safe — make the deploy path safe BEFORE it is automated

The deploy script recreates production containers with no dry-run and no
confirmation. Automating it (to clear X15's stale-deploy item) without a safe
path first is how a homelab becomes an outage.

The work, in order: (1) a `--dry-run` mode that stages, builds and verifies
WITHOUT recreating containers — the staging half is already side-effect-free;
(2) a confirmation gate for the real run (an explicit flag, not a prompt — a
campaign runs non-interactively); (3) a post-deploy verification that asserts
the deployed bundle's `builtAt`/hash matches the staged tree, so "deployed"
means deployed and not "the container restarted"; (4) THEN the campaign can
redeploy prod and re-measure the three PROD-FLIP rows.

Floor: `--dry-run` completes without touching containers (proven); the real run
requires an explicit flag; the post-deploy verification compares the live
bundle to the staged one and fails loudly on a mismatch; `scripts/deploy-legion.sh`
documents all of it. Whether prod actually gets redeployed is a SEPARATE,
explicit step — a campaign does not recreate production containers as a side
effect of a code task.

## X32 wo-release-dryrun — rehearse the release without cutting it (harness)

X15 said the v1.0.0 tag "stays a human gate; never auto-created". Agree — but a
gate nobody has rehearsed is a guess. `release-checklist.md` has 32 items and no
evidence that any of them has ever been walked end to end.

The work: walk the checklist against the CURRENT tree and record, per item,
PASS / FAIL / NOT-APPLICABLE with the command that decided it. Emit
`census/ledger/release-dryrun-results.json` + a section in the checklist's
companion doc. Do NOT tag, do NOT publish, do NOT deploy — a dry run measures
readiness, it does not exercise the gate.

Floor: every one of the 32 checklist items carries a verdict and its deciding
command; the artifact emits; the FAIL items are named (a checklist that is all
PASS on an unrehearsed path is a checklist nobody ran); zero tags, zero
publishes, zero deploys.

## The execution order (dependency-true)

```
X25 wo-traversal-fix (running) ─→ X26 wo-auth-gaps ─→ X27 wo-security-ledger ─┐
X28 wo-harness-audit ─→ X29 wo-allow-premise-guard ───────────────────────────┤
X31 wo-rollback-path ─→ X30 wo-deploy-safe ─→ X32 wo-release-dryrun ──────────┴─→ the owner's tag decision
```

X31 before X30 (a deploy path needs its way back before it gets automated).
X30 before X32 (a release rehearsal on a path with no rollback is theatre).
X32 is the last campaign in the queue: it measures readiness and stops — the
tag itself stays the owner's.

## What this track deliberately does NOT do

- **No automatic tag, publish or prod deploy.** X15's rule stands: the tag is a
  human gate. X30 makes the deploy path SAFE; it does not decide when to use it.
- **No re-queueing of what is already done** (mirror sync) or already named
  (the 37 L4 deferrals) or directive-bound (Phase 4). Each rejection is recorded
  above with its measurement, so the next planner does not re-litigate it.

---

# The demo track — show WO next to OO, honestly (X33–X35)

Added 2026-12-29, HONED 2026-12-29 after a second measurement pass found the
ground truth — which changed X33's scope materially:

## THE DISCOVERY: a side-by-side demo ALREADY EXISTS and is LIVE

`https://world-office.graphwiz.ai/demo/` (repo `wo-website/demo/`, 177-line
index.html) is **already a WO-vs-OO comparison**: a `.row` grid of
`1fr 1fr`, an "OnlyOffice Referenz-Engine" panel, an embedded WO editor, the
OO API loaded from `world-office-demo.graphwiz.ai`. It is reachable (200).

**But it compares `word-dom`** — the DOM-editor (35 controls, parity 35/35
gaps 0) — **not `ribbon-leptos`** (the real editor, 207 controls, parity
0 gaps / ok 160). And it shows **zero comparison numbers**: no parity line, no
gaps, no pixel-match, no keep-rate (`grep -icE 'gaps|0/207|97.0|57/94'` = 0).

So the task is NOT "build a side-by-side" — it is "**rebuild the existing one
around ribbon-leptos and the census numbers**". That is a different, smaller,
honest thing.

## The measured weaknesses of the existing demo (each becomes work)

| weakness | measurement |
|---|---|
| compares **word-dom** (35 controls), not **ribbon-leptos** (207 controls, the real editor) | `demo/word-dom/wo-word-dom-*.wasm` staged; no ribbon dist on the site |
| **zero comparison numbers** | `grep -icE 'gaps|0/207|97.0|57/94' index.html` = **0** |
| the OO golden is **33 days old** (capturedAt 2026-11-27, de-DE, 827×874) | `jq -r .capturedAt` — OO updates constantly; a demo against a 33-day-old snapshot must say so |
| the two live OO instances are **DIFFERENT image digests** — `nc-ooh-onlyoffice-1` = `3ab6ebc7…`, `oo-rig-ds` = `9f1f9ada…` | `docker inspect` — the census's golden came from one; pointing a pane at the other compares against a DIFFERENT OO version. The demo must NAME the version it compares against |
| the OO golden is **de-DE** (`Bericht.docx`, locale `de-DE`) and the WO side is captured with `--tag demo827-de-DE` at the same 827px | so the comparison is locale+width-matched TODAY, but nothing guarantees a future capture stays matched |

## The comparison basis the plan inherits (all real, all committed)

- `gate/oosurface/oo.json` — OO's ribbon DOM: tabbar 12 entries + per-tab geometry
- `gate/oosurface/groups-oo-golden.json` — control-level group goldens
- `gate/oosurface/oo-fullscreen-golden.png` + `fullframe-diff.py` — X11: **97.0%**
- `census/ledger/beh29-oo-reference.json` — the behaviour join
- `scripts/make-demo-docx.py` — demo.docx + the embedded base64, cannot drift
- `deploy/demo/` — compose + nginx + autostart
- `wo-website/demo/` — the live page, its grid, its OO embed
- OO document fixtures: `Bericht.docx` at `/home/weiss/world-office/demo/files/`
  AND `/home/weiss/git/wo-website/demo/files/`

## X33 wo-demo-side-by-side (HONED): rebuild the existing demo around ribbon-leptos + census numbers

1. Stage the **ribbon-leptos** dist (the 207-control editor) on the demo site
   beside word-dom (or replacing it — the ledger has both; the rig can switch).
2. **Numbers panel from the artifacts, baked at build with a grep-able source
   path per figure**: per-tab oosurface coverage, `PARITY ribbon-leptos
   controls=207 ok=160 gaps=0`, pixel-match 97.0%, ODT keep-rate 57/94, and the
   4 named gaps (sheet insertTable, presentation formatPainter + insertIcons,
   visio toggleEditorMode).
3. **Name the OO version and the capture date** the demo compares against
   (the digest / DocumentServer version, + `capturedAt`) — and pin the OO
   container the rig uses, so a silent OO upgrade cannot change the
   comparison out from under the numbers.
4. The gaps render visibly. A stale artifact fails the page loudly.

## X34 wo-demo-tour (unchanged in substance, one addition)

Same fixture rule (make-demo-docx.py, no second fixture), same ledger-verdict
rule. ADDITION: the tour must state which editor it drives per step — the
word-dom editor and ribbon-leptos have different surfaces, and a tour that
mixes them without saying so is a false demo.

## X35 wo-demo-deploy (HONED): the demo site is a SEPARATE repo

`wo-website` is its own repo (`github.com/tobias-weiss-ai-xr/wo-website`),
not part of the server tree. So this campaign: (a) updates that repo's
`demo/` with the rebuilt rig; (b) its own CI/verification (the site is
deployed from that repo, 200 today); (c) the README demo section with the
"what this does NOT prove" list; (d) a **re-capture of the OO golden** if the
demo is to compare against LIVE OO rather than the 33-day-old snapshot —
clearly labelled which it is.

## What this track deliberately does NOT do

- **No tag until the evidence exists.** X15's verdict + X23's clean audit +
  X24's property list are the precondition; a tag before that repeats the
  2026-12-06 mistake.
- **No security rewrite.** The audit proves properties; a rewrite is a
  different campaign with a different owner.
- **No silenced advisories.** An unfixed advisory is named in the CHANGELOG and
  the verdict, not `ignored` into green.

---

# The security track — X24's findings are LIVE holes, not notes (X25–X26)

Added 2026-12-29 after auditing the overnight campaigns. X24-AUDIT did exactly
what it was scoped to do: it enumerated the properties, pinned them with tests,
and **recorded five findings instead of hiding them**. Auditing those five
findings changed the plan: two of them are not "properties that do not hold" —
they are **exploitable holes in the shipped server**.

## X24-F4 / X24-F5 — arbitrary file read, VERIFIED (measured by X24, quoted here)

From `docs/auth-wopi-security-properties.md` (X24's own words):

> **X24-F4 (route `/dictionaries/{*path}`)** — the `..` guard exists but the
> `Path::join` is not canonicalized. A percent-encoded absolute target makes
> `join` DISCARD the dictionaries root: `GET /dictionaries/%2fetc%2fhosts`
> serves `/etc/hosts` with **200** and the exact file bytes (measured). No
> `canonicalize`/`starts_with(root)` containment anywhere in the leg.

> **X24-F5** — the same on the editor-asset legs.

Verified by me 2026-12-29: the route is REAL and registered —
`core/crates/wo-docserver/src/lib.rs:374` `.route("/dictionaries/{*path}",
get(serve_dictionary))`. The P4.1 test proves `..` is blocked (raw, encoded,
embedded) and P4.4 proves the UI fallback neutralizes absolute targets — so the
codebase KNOWS how to do this correctly in one leg and does not in these two.
That makes the fix mechanical and the regression test already written (X24's
finding tests fail today; they must pass after).

**X25 wo-traversal-fix — close F4/F5 (server, URGENT, first in the queue).**
Canonicalize + `starts_with(root)` containment on both legs (the P4.4 pattern
is the house template), keep X24's `..` tests green, and flip the two finding
tests from FAIL to PASS. A finding test that cannot pass is the proof.

Floor: `GET /dictionaries/%2fetc%2fhosts` and the editor-asset equivalent no
longer serve the file (403/404); X24's P4.1/P4.4 `..` tests still pass;
`auth_audit::p4_finding_*` tests now PASS (they are the regression proof —
leaving them failing would be leaving the hole open); `cargo fmt --all --check`
clean; `cargo clippy --workspace --all-targets -- -D warnings` = 0 errors;
all workspace lib tests pass; CI green; `cargo audit` stays at 0
vulnerabilities.

**DONE — X25-TRAVERSAL closed F4/F5 (2026-12-29).** Canonicalize +
`starts_with(root)` containment (`editor_serve::contained_under`) now guards
both legs after the join: resolved-outside ⇒ 403, missing ⇒ 404. The two
X24 finding pins were renamed-in-place to containment proofs —
`p4_dictionary_absolute_targets_are_contained_in_the_root` and
`p4_editor_assets_absolute_targets_are_contained_in_the_ui_root` — and both
were verified to FAIL while the pre-fix handler was in place (the escape file
came back 200 with its exact bytes) and PASS after. P4.1/P4.4 stay green; the
ledger (`docs/auth-wopi-security-properties.md`) flips P4.2/P4.3 to HOLDS.

## X24-F1 / F2 / F3 — the remaining three findings (server, second)

- **F2 (WOPI token `iss`)** — `Claims` (wopi.rs) has no issuer field, so a
  token minted for one purpose is accepted where another is expected.
- **F1 / F3 (auth gate coverage)** — every mutating `/api/*` route rejects an
  unauthenticated caller (all 23, walked), but the two **non-`/api` legs**
  (`/hosting/wopi/{*path}` and one more, named in the doc) are outside the
  gate's prefix and answer differently.

These are real but narrower than F4/F5: F2 is a token-scope weakness (a valid
token, wrong context) and F1/F3 are gate-coverage gaps on two named routes.
Fix them or, where a fix requires a product decision (e.g. what issuer the
WOPI provider should mint), record the decision needed — do NOT silence the
finding test.

Floor: each of F1/F2/F3 either CLOSED (its finding test passes) or recorded
with the exact product decision it needs; no finding test deleted or weakened;
the same CI/test/audit floors as X25.

## X27 wo-security-ledger — the findings become LEDGER rows (harness, third)

**The gap the audit found:** the five X24 findings have **NO ledger row** —
`jq '[.features[] | select(.feature|test("X24-F"))] | length'` = **0**. They
are documented in `docs/auth-wopi-security-properties.md` and pinned by tests,
but the ledger (the thing every audit re-emits and every verdict quotes) does
not know they exist. A finding that is not in the ledger is a finding that
disappears at the next re-tier.

The work: add the security rows to the ledger (the build.py merge tuple and
coverage-check APPS conventions, as CM-PDF-VISIO and X7 did), one row per
property class with its verdict (HOLDS / FINDING-closed / FINDING-open), the
evidence tag, and the level rules applied honestly — a closed hole is not an
L3 feature, it is a security property with its proof. Regenerate, keep the
guards green, and make X15's re-emit able to quote them.

Floor: every X24 property class has a ledger row with its verdict and evidence;
row count grows by exactly the security rows (no drift); build.py,
coverage-check, test-no-parked and stale-evidence all green; totals == scan.

## The execution order (dependency-true)

```
X25 wo-traversal-fix (F4/F5 — URGENT) ─→ X26 wo-auth-gaps (F1/F2/F3) ─→ X27 wo-security-ledger ─┐
                                                                                                  ├─→ X15 v1-readiness re-emits
X15 (currently running) ──────────────────────────────────────────────────────────────────────────┘
```

X25 is first and urgent: an unauthenticated arbitrary-file-read on a registered
route is a CVE, not a backlog item. X26 follows (same surface, narrower
findings). X27 lands the whole security tier in the ledger so the next audit
cannot forget it. X15 re-emits last — it is running now and will need a
re-run after these land (that is normal: an audit measures the HEAD it runs
on).

## What this track does NOT do

- **No new scan tooling.** X24's property ledger + finding tests are the
  detection; they already work (they found this).
- **No silent closure.** Every finding is closed by its own test turning green,
  or recorded with the decision it needs.
- **No ledger cosmetics.** The security rows carry verdicts and evidence, not
  a level bump for appearance.

---

# The dependency-hygiene track — what the audits did NOT cover (X28–X29)

Added 2026-12-29 on the fly, while X25 was running. Two measurements turned up
gaps that no campaign has covered, and one honest justification that deserves
to be recorded rather than re-litigated.

## Measured findings

| finding | measurement | status |
|---|---|---|
| **wo-test-harness has 4 open dependabot alerts** | `gh api .../dependabot/alerts?state=open`: **1 critical + 1 high + 2 moderate** — `zip <= 9.0.4` (critical), `zip >= 1.3.0` and `zip >= 0.6.0` (high), `rsa < 0.10.0` (medium) | NEVER AUDITED. X23 covered the *server*; the harness is a Rust workspace of its own (`conformance`, `conformance-docx`, `sheet-oracle/engine`) and nobody has run an audit on it |
| the harness's vulnerable `zip` is TRANSITIVE | `cargo tree -i zip@2.6.1`: pulled by `wo-docx-renderer`, `wo-odf`, `wo-office-utils`, `wo-ooxml` — all vendored from the server's `main` at `7cd8ec36` | so the harness inherits the server's pin; fixing one may fix both, but they must be verified SEPARATELY |
| the harness's `rsa` | `rsa 0.9.10 <- jsonwebtoken 10.4.0 <- wo-conformance` | a direct dep of the conformance crate |
| **the SERVER pins `zip = "2"` (resolves 2.4.2)** — the vulnerable range | `Cargo.toml:99`; `cargo tree -i zip` = 2.4.2 | **already dispositioned by X23, honestly** — see below |

## X23's zip allow-list is HONEST — recorded so nobody "fixes" it wrongly

`.cargo/audit.toml` allows the zip extract-family advisories
(RUSTSEC-2026-0367/0368/0369/0429 + one more) with this reasoning, verbatim:

> zip 2.4.2 extract()-family advisories. Codebase never calls
> `ZipArchive::extract` / `ZipStreamReader::extract` (grep-verified); wo-*
> crates only read entries via `by_name`/`by_index` into memory.
> Remove when the zip 2 -> 9 migration lands.

**I verified the premise 2026-12-29:** `grep -rn 'ZipArchive::extract\|\.extract(' `
across wo-docx-renderer, wo-epub and wo-docserver returns **nothing** — the
codebase genuinely never extracts to disk, so an extract-path traversal cannot
reach it. The allow is correct. What is NOT correct is leaving it implicit:
an allow-list entry with a *verifiable* premise is a control, and the
verification must be re-run when the premise can change (someone adds an
`extract()` call). That is X28's job.

## X28 wo-harness-audit — audit the harness (the repo nobody scanned)

The harness has never had a dependency audit. Run `cargo audit` on the harness
workspace, disposition every finding the same way X23 did (fix, or allow with
the RUSTSEC ID + reason + a VERIFIABLE premise), and clear the 4 dependabot
alerts (2 of which are the critical/high `zip` ones).

The zip/rsa situation: `zip` is transitive from the server's vendored crates,
`rsa` is direct (`jsonwebtoken` in `wo-conformance`). A bump may be blocked by
the vendored pin — if so, that is a finding naming the vendored crate and the
commit it came from (`7cd8ec36`), not a silent allow.

Floor: `cargo audit` on the harness workspace exits clean (fixed or
allowed-with-evidence); the 4 dependabot alerts are closed or dispositioned
with the same evidence standard; `cargo build --workspace` and
`cargo test --workspace` stay green; the allow entries carry a premise that a
future reader can RE-RUN (a grep command, not a claim).

## X29 wo-allow-premise-guard — the allow-lists must be re-verified, not trusted

X23's allow-list is correct TODAY. It becomes wrong the day someone calls
`ZipArchive::extract()` — and nothing would notice. The harness's census is
exactly the place to notice: a probe that greps the server tree for the
forbidden call and fails if it appears turns every allow's premise into a
tested control.

The work: for each allow entry in the server's `.cargo/audit.toml` and the
harness's (once X28 lands), a census probe asserting its premise still holds —
for the zip family: **no `ZipArchive::extract` / `ZipStreamReader::extract`
call anywhere in the server tree**; for any other allow: its own stated
premise, expressed as a checkable command. Wire it into the census so X15-style
audits run it, and record in GATES.md that an allow without a probe is a
time-limited waiver.

Floor: every allow entry has a probe; each probe PASSES today (the premises
were verified by hand 2026-12-29); a deliberately-added `extract()` call in a
scratch copy makes its probe FAIL (the negative test — a probe that cannot
fail is not a probe); the census runs green.

## The execution order (dependency-true)

```
X25 wo-traversal-fix (running) ─→ X26 wo-auth-gaps ─→ X27 wo-security-ledger ─┐
                                                                              ├─→ X15 re-emits
X28 wo-harness-audit ─→ X29 wo-allow-premise-guard ───────────────────────────┘
```

X28/X29 are independent of the security track (different repo, different
surface) but both must land before the next audit re-emit, because an audit
that reports "0 vulnerabilities" while a critical dependabot alert sits open
on a sibling repo is reporting on half the tree.

## The standing rule this track adds

**An allow-list entry is a control, not a conclusion.** Every waiver carries
(i) the advisory ID, (ii) the reason, (iii) a premise a future reader can
RE-RUN as a command, and (iv) a probe that fails when the premise breaks.
X23 satisfied (i)–(iii) by hand; X29 makes (iv) permanent.

---

# The operations track — closing X15's owner items that ARE automatable (X30–X32)

Added 2026-12-29 on the fly. X15's verdict named four OWNER items. Auditing
them: **two are already automated, one is correctly not automatable, and one is
a real gap with a sub-gap nobody had noticed.** This track takes the automatable
half and records the rest honestly.

## The four owner items, measured

| X15's owner item | measurement | verdict |
|---|---|---|
| **1. Deploy freshness** — prod runs dist `fa1d3a44` (2026-12-26), predating both X6 flip carriers; `PROD-FLIP-STALE ×3` (page.a3, page.custom-margins, page.us-letter) | prod IS reachable from this host (`https://editor.cloud.graphwiz.ai/word/` → **200**), so the staleness is *verifiable*, not hearsay. `scripts/deploy-legion.sh` exists (stages all six wasm editors, builds the docserver image, recreates the compose containers, verifies the live endpoints) — but it has **no dry-run** and no confirmation gate, and it recreates production containers | **X30 — automatable, but only with a safe path first** |
| **2. Mirror sync** at release time | **already automated**: the watchdog's `complete_campaign` calls `sync_mirrors()` on every campaign completion, and `scripts/push-mirrors.sh` retries Codeberg 8×15s with GitHub as the source of truth | **NOTHING TO QUEUE** — recorded so nobody re-queues it |
| **3. The 37-row L4-deferred ODT set** | measured: the ledger carries exactly **57 L3 + 37 L4** rows tagged `wo-odt-serde`, and `knowledge/ODT-PLANE.md` names **97 table rows** — the register IS per-row, not bucketed | **NOTHING TO QUEUE** — the deferrals are already named; reopening one is a scoped campaign, not roadmap drift |
| **4. Phase 4 (Android / desktop)** | deferred by the 2026-12-06 cloud-focus directive | **NOT QUEUEABLE** — a directive, not a finding |

## The sub-gap nobody had noticed: there is NO ROLLBACK

`ls scripts/*rollback* scripts/*revert*` → **nothing**. `release-checklist.md`
(117 lines, 32 items) mentions rollback **zero times**. So the deploy path can
move production forward and has no documented way back — which is precisely the
condition that makes an un-dry-runnable deploy script dangerous.

**X31 wo-rollback-path — the way back (server, small).** A
`scripts/rollback-legion.sh` (or a documented section of the deploy script)
that returns production to the PREVIOUS staged bundle: the deploy script already
stages to `/tmp/editor-ui-$SHA` and swaps a symlink rather than writing through
it, so the rollback primitive is the symlink — but it must be tested, timed,
and written down. Plus the rollback section `release-checklist.md` is missing.

Floor: a rollback script exists and its mechanism is proven (the staged
directory + symlink swap, verified against a test deploy or a dry-run mode);
`release-checklist.md` gains a rollback section naming the commands, the
expected duration and the verification step; the deploy script documents how to
reach it. No production container is touched by authoring this.

## X30 wo-deploy-safe — make the deploy path safe BEFORE it is automated

The deploy script recreates production containers with no dry-run and no
confirmation. Automating it (to clear X15's stale-deploy item) without a safe
path first is how a homelab becomes an outage.

The work, in order: (1) a `--dry-run` mode that stages, builds and verifies
WITHOUT recreating containers — the staging half is already side-effect-free;
(2) a confirmation gate for the real run (an explicit flag, not a prompt — a
campaign runs non-interactively); (3) a post-deploy verification that asserts
the deployed bundle's `builtAt`/hash matches the staged tree, so "deployed"
means deployed and not "the container restarted"; (4) THEN the campaign can
redeploy prod and re-measure the three PROD-FLIP rows.

Floor: `--dry-run` completes without touching containers (proven); the real run
requires an explicit flag; the post-deploy verification compares the live
bundle to the staged one and fails loudly on a mismatch; `scripts/deploy-legion.sh`
documents all of it. Whether prod actually gets redeployed is a SEPARATE,
explicit step — a campaign does not recreate production containers as a side
effect of a code task.

## X32 wo-release-dryrun — rehearse the release without cutting it (harness)

X15 said the v1.0.0 tag "stays a human gate; never auto-created". Agree — but a
gate nobody has rehearsed is a guess. `release-checklist.md` has 32 items and no
evidence that any of them has ever been walked end to end.

The work: walk the checklist against the CURRENT tree and record, per item,
PASS / FAIL / NOT-APPLICABLE with the command that decided it. Emit
`census/ledger/release-dryrun-results.json` + a section in the checklist's
companion doc. Do NOT tag, do NOT publish, do NOT deploy — a dry run measures
readiness, it does not exercise the gate.

Floor: every one of the 32 checklist items carries a verdict and its deciding
command; the artifact emits; the FAIL items are named (a checklist that is all
PASS on an unrehearsed path is a checklist nobody ran); zero tags, zero
publishes, zero deploys.

## The execution order (dependency-true)

```
X25 wo-traversal-fix (running) ─→ X26 wo-auth-gaps ─→ X27 wo-security-ledger ─┐
X28 wo-harness-audit ─→ X29 wo-allow-premise-guard ───────────────────────────┤
X31 wo-rollback-path ─→ X30 wo-deploy-safe ─→ X32 wo-release-dryrun ──────────┴─→ the owner's tag decision
```

X31 before X30 (a deploy path needs its way back before it gets automated).
X30 before X32 (a release rehearsal on a path with no rollback is theatre).
X32 is the last campaign in the queue: it measures readiness and stops — the
tag itself stays the owner's.

## What this track deliberately does NOT do

- **No automatic tag, publish or prod deploy.** X15's rule stands: the tag is a
  human gate. X30 makes the deploy path SAFE; it does not decide when to use it.
- **No re-queueing of what is already done** (mirror sync) or already named
  (the 37 L4 deferrals) or directive-bound (Phase 4). Each rejection is recorded
  above with its measurement, so the next planner does not re-litigate it.

---

# The demo track — show WO next to OO, honestly (X33–X35)

Added 2026-12-29. The question was "how do we improve the demo (side-by-side
with OnlyOffice) so users get a comprehensive idea of what WO can do". Before
proposing anything, I measured what already exists and what actually RUNS — and
the answer changed the shape of the plan twice.

## What already exists (measured, not assumed)

| asset | state | what it gives a demo |
|---|---|---|
| **`gate/oosurface/oo.json`** | real file, captured 2026-11-27 from `onlyoffice-demo` opening `Bericht.docx` at 827×874, locale `de-DE` | OO's ribbon DOM measured: `tabbar` with 12 entries (key/label/x/y/w/h), per-tab geometry |
| **`gate/oosurface/groups-oo-golden.json`** | real file | OO's toolbar/panel geometry AND its group layout per tab — a CONTROL-level golden |
| **`gate/oosurface/oo-fullscreen-golden.png`** + `fullframe-diff.py` | real, and X11 ran it: **97.0% pixel match** (tolerance 40, ≥90 gate) at 827×1064 | a working visual-diff pipeline against OO's rendered page |
| **`census/ledger/beh29-oo-reference.json`** | real (schema/type/reference/inputScript/state/join/assertion) | the behaviour-level join: a scripted input, OO's expected state, WO's observed state |
| **`scripts/make-demo-docx.py`** | real; regenerates `assets/demo.docx` AND the base64 block embedded in `wo-docserver/src/lib.rs` from the same bytes | a showcase document that cannot drift between the image and the embedded fallback |
| **`deploy/demo/`** | real: docker-compose.yml (9.9 KB), nginx config, autostart.sh, .env.example | a deployment shape for a demo stack |
| **`tests/coediting-demo.gif`** + `scripts/create-demo-gif.js` | real | the collab demo exists as a gif |

## What actually RUNS right now (this is the part that matters)

```
$ docker ps --format '{{.Names}}\t{{.Status}}' | grep -iE 'onlyoffice|oo-rig'
nc-ooh-onlyoffice-1   Up 2 weeks (healthy)
oo-rig-ds             Up 2 weeks          (onlyoffice/documentserver:latest)
$ curl -s http://127.0.0.1:8099/healthcheck
true
```

**Two OnlyOffice instances are live and healthy on this host**, one of them
(`oo-rig-ds`) published on `:8099` and answering its healthcheck. The census has
already been capturing OO's DOM from a container named `nc-ooh-onlyoffice-1` for
months. So a side-by-side demo is not a research project — **the hard part
(measuring OO) is already built and running.**

## The honest constraint the demo must respect

Everything above measures WO against OO **at the control and pixel level**, and
the results are mixed in a way a demo must not hide:

- word parity: **0 gaps of 207 controls** (ok 160) — genuinely strong
- but: sheet **1 gap**, presentation **2**, visio **1** (TOTAL 4, all named)
- fullframe pixel match **97.0%**, not 100%
- oosurface: coverage 100% on 8 tabs, 92.86% on ins/review
- the ODT keep-rate is **57/94**, not 94/94
- and prod is running a **stale bundle** (X15's finding)

A demo that claims parity and gets checked is worse than no demo. The plan
therefore builds the demo ON the census artifacts — the same numbers the audit
emits — so the demo cannot overstate what the gates do not.

## X33 wo-demo-side-by-side — the comparison rig (server, the core)

A single local page (or two panes) that renders **WO and OO side by side on the
same document**, with the comparison numbers underneath, all read from the
committed artifacts:

- **Pane A**: WO's editor on the local dist (the house boot check proves it's up).
- **Pane B**: OO — either the live `oo-rig-ds` on `:8099` (it is running and
  healthy) or a captured frame from the golden pipeline, clearly labelled which.
- **The same document** in both: `assets/demo.docx` (the one
  `make-demo-docx.py` generates, so the showcase file cannot drift).
- **The numbers panel, from the artifacts, not from prose**: per-tab control
  coverage (the oosurface verdicts), the parity line (`PARITY ribbon-leptos
  controls=207 ok=160 gaps=0`), the pixel-match percentage, the ODT keep-rate,
  and the 4 named gaps. Each figure carries the command or artifact it came from.
- **The gaps are SHOWN, not hidden**: the 4 named parity gaps and the oosurface
  height finding render as visible items, because a user who discovers them
  anyway should find the product honest rather than caught out.

Floor: the rig runs locally and shows both panes on the same document; every
number on the page is read from a committed artifact (a grep-able path, not a
literal in the HTML); the gaps section lists the named gaps; a stale artifact
fails the page loudly rather than rendering last quarter's numbers.

## X34 wo-demo-tour — the guided walkthrough (server, second)

A side-by-side shows differences; a tour shows **what WO can do**. A scripted
tour drives real operations in both editors on the same fixture and captures
each step: open → format → table → comment → track-changes → collab → export.
For each step the tour states, from the ledger: what WO does, what OO does, and
the verdict (equivalent / WO-honest-gap / OO-only). Reuse `make-demo-docx.py`'s
fixture and the census's probe patterns — do not invent a second fixture.

Floor: every tour step names its ledger row and verdict; a step WO cannot do is
labelled (the ledger's L4 deferrals are exactly this: 11 math, 8 chart, 4
tracked-changes, 4 draw:frame — named, not hidden); the tour is re-runnable
from the committed artifact.

## X35 wo-demo-deploy — put it where users can see it (harness/server, last)

`deploy/demo/` exists (compose + nginx + autostart) but nothing says the demo
is part of it. Wire the rig + tour into the demo compose so a visitor reaches a
URL, and state plainly in the README what the demo proves and what it does not.

Floor: the demo stack brings up the rig; the README's demo section quotes the
same artifact numbers; no claim in the README exceeds an artifact.

## What this track deliberately does NOT do

- **No parity claim the artifacts do not make.** The demo renders the census's
  own numbers; if a gate is red, the demo shows it red.
- **No OO scraping beyond what the census already does.** The goldens exist;
  the rig reads them (or the live container, clearly labelled).
- **No marketing page.** A demo that hides the 4 gaps and the 57/94 keep-rate
  is the v1.0.0 release notes again — and that already had to be withdrawn.

---

# The zip migration — the durable fix for the whole zip family (X36)

Added 2026-12-29 when closing the gaps: X23 (server) and X28 (harness) both
**allowed** the zip@2.x extract-family advisories with tested premises instead
of fixing them, because `zip` is unpinnable from the harness (it is transitive
from the server's vendored crates, FINDING F1). The waivers are *tested
controls* — but a tested waiver is still a waiver, and the advisory that forced
the dependabot dismissals (GHSA-m665-v7pm-7grj / CVE-2026-115905, CVSS 9.4
"Zip Cloaking": CDFH/LFH parser differential → security-gateway evasion →
arbitrary file overwrite → RCE, fixed in 9.0.5) makes the durable fix worth its
cost. All three dependabot alerts were dismissed with reason `fix_started` —
this campaign is the "started".

## X36 wo-zip-nine — migrate the server to zip 9 (server)

MEASURED 2026-12-29: the server pins `zip = "2"` (Cargo.toml:99, resolves
2.4.2). The migration surface is bounded and counted:

- **25 call sites** across 8 files: `wo-docserver` (docx_util, plugins, render,
  wopi_tests), `wo-docx-renderer` (pipeline, roundtrip), `wo-epub` (parser,
  roundtrip)
- **27 uses** of the `SimpleFileOptions`/`FileOptions` API (the main 2→9
  breaking change: `FileOptions` → `SimpleFileOptions`, method renames)
- the harness inherits the fix through its vendored crates — **both repos'
  advisories clear with one migration**, and X28's FINDING F1 expires by its
  own terms

THE WORK: bump `zip = "9"` in the server workspace (and `wo-epub`'s own pin),
work through the 25 call sites (the API diff is mostly mechanical renames),
then: `cargo build --workspace` green; all workspace lib tests green;
`cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --
-D warnings` = 0 errors; CI green; the six-editor parity TOTAL gaps stay ≤ 4;
the harness `cargo audit` clean **without the zip waivers** (X28's allow
entries are removed — that is the point), and the dependabot alerts stay closed
automatically.

Floor: `cargo audit` clean on BOTH repos **with the zip-family allow entries
REMOVED from `.cargo/audit.toml`** (an allow that outlives its advisory is
dead weight); all 25 call sites migrated (grep `SimpleFileOptions` count
matches the new API); every floor above green; X29's premise probe for the zip
premises is REMOVED (its premise no longer exists — the probes for any
remaining allows stay). A call site whose 2→9 semantics genuinely changed is a
FINDING with the behavioral diff — not a silent workaround.

## word-dom RETIRED (2026-12-29, owner directive)

The word-dom approach — the contenteditable semantic-DOM spike, the sixth
editor — is retired completely. The demo face stopped linking it earlier the
same day; the same day the format matrix made ribbon-leptos standalone-honest.

REMOVED: the app crate (apps/web/apps/word-dom), the WD-BRIDGE compile-gate
adapter (core/crates/wo-ooxml/word-dom + wo-ooxml's dev-dep), its CI workflow
(.github/workflows/word-dom-gate.yml), the docserver routes (/word-dom/),
the deploy staging pair + compose mount wiring, the parity sweep's word-dom
line (now 5 editors), bundle-size's entry, the demo's word-dom dir, the
wo-worddom-deploy timer.

KEPT (the audit trail — history is never deleted): every committed census
artifact (word-dom-flows-results.json, the 22/22 accept logs, the PARITY
word-dom lines in ledger history) — the spike's measurements remain true
statements about the past. wo-ooxml-ops itself stays: it is shared core
infrastructure (word-dom was one consumer, not the reason it exists).

The architecture bet is recorded: the browser owning layout/caret/IME while
Rust owns the model (the Pivot-1 kill criterion — caret survives every
keystroke) is PROVEN by the spike's flows and lives on inside ribbon-leptos's
model/reconcile design. The second editor was the experiment's second copy,
not a product lane.

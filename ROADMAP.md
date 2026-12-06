# World-Office Roadmap

**Rewritten:** 2026-12-04 (replaces the 2026-10-27 version, which predated the
wo-oosurface ribbon-parity campaign).
**Basis of truth:** the feature ledger (`wo-test-harness/census/ledger/`) —
542 rows scored L0–L4, re-scored 2026-11-21 against the live prod editor;
plus the ribbon-leptos parity gates (`apps/web/apps/ribbon-leptos/gate/`).
**Architecture docs:** `../docs/arc42/` (workspace) + `wo-test-harness/docs/arc42/`.

---

## Where we are (2026-12-04)

- **Feature ledger: L0 0 · L1 319 · L2 146 · L3 37 · L4 32 (542 rows)**
  (re-scored 2026-12-04 by the fixed `link-dialog-l4` probe — wo-test-harness
  6147a92 — the last L0 row is now L1). All formerly-L0 rows are L1+.
- **Ribbon surface parity vs OnlyOffice: COMPLETE** — wo-oosurface campaign 15/15
  tasks merged on `leptos-port` @ c1912724. Gates on merged HEAD: 10/10 tabs PASS
  (8 at 100% coverage, ins/review 93%, 0 findings, height 108 vs OO 116);
  right-click context menu (11 OO items) + sidebar (5 panels) captured and scored;
  fullframe pixel-diff 95.6% (≥90 gate); tabbar File + contextual Chart Design clean.
- **AI value path wired end-to-end in code**: `index.html` defaults
  `window.AI_BASE_URL` to same-origin; docserver serves `POST /ai/generate`
  (ai.rs; the previous single-inline-handler layout was split in the wo-refactor
  campaign); live `editor.cloud.graphwiz.ai/ai/generate` answers.
  Provider: the single existing litellm instance `192.168.42.20:4000`
  (AI_BASE_URL default in ai.rs; no new gateway will be provisioned, key via
  AI_API_KEY/LITELLM_API_KEY). `gate/ai-roundtrip.sh` ALL PASS:
  wired leg lands markdown, unwired leg stays honest and does not mutate the doc.
- **Command dispatch:** gaps 0 of 214 (ok 157, err 19, DEAD 0); `cargo test --lib`
  225 green; generated ribbon spec up to date (12 tabs / 56 groups / 205 controls).
- **Refactor backlog: DONE by the wo-refactor campaign (2026-12-04, base
  leptos-port 57ac2e9c, 9/9 tasks).** `wo-docserver/src/lib.rs` 2 854 → 341 lines;
  `wo-x2t/src/converters.rs` 20 901 lines split into per-format modules; `wo-ooxml`
  parser/serializer split by OOXML part; ribbon ops 29-link `or_else` chain replaced
  by an OWNED-keyed static registry. All gates re-measured on merged HEAD:
  gaps 0/214, parity 10/10 (plugins + ai now 100%), fullframe ≥90, ai-roundtrip
  ALL PASS, spec --check up to date, `cargo test` green (details per item in Phase 3).
- **Persistence:** 13/13 round-trip commands survive html→docx→html verbatim
  (converter gates 10/10; wo-html 112 / wo-ooxml 98 / wo-x2t 439 green after split).
- **Production:** Rust docserver live behind `editor.cloud.graphwiz.ai`
  (OpenCloud/WOPI), zero pageerrors.

---

## Phase 0 — Close the ledger (the real L0 rows)

**Status 2026-12-04: closed.** Ledger re-score 2026-11-21 showed L0 = 1 and that
row was a broken probe (`dialog.link-dialog.l4`, browser launch error); re-scored
2026-12-04 by the fixed probe (wo-test-harness 6147a92,
`census/ledger/link-dialog-l4.test.mjs` runs green). All previously-L0 rows are L1+:

- [x] **`insert.insert-spreadsheet`** — L1 (Insert ▸ Mehr ▸ Spreadsheet present).
- [x] **`references.dlg-bookmarks`** — L1 (bookmark dialog present).
- [x] **`plugins.plugin-manager`** — L1 (plugins dialog present).
- [x] **`statusbar.btn-doc-spell`** — L1 (statusbar toggle present).
- [x] **Backstage sections** — WO backstage now exposes Home/Layout/References/
      Collaboration as tabs (L1 each); the OO-vs-WO backstage shape decision is
      recorded in the ledger rather than as 4 L0 rows.
- [x] **`dialog.link-dialog.l4`** — L1 (probe fixed, dialog present; depth scoring
      stays in Phase 2).

**Remaining honest work in this area:** L2 behavior depth on the new surfaces
belongs to Phase 2.

**Acceptance (met):** ledger L0 = 0 (was 1, broken probe). Roundtrip 13/13.


## Phase 1 — Converter residuals & documented ceilings

**Status 2026-12-04: wo-finish (9/13) + wo-refactor campaign closed all leftovers
(2026-12-04, base leptos-port 57ac2e9c).**

- [x] `w:sdt` docx emitter — see `../plan/CONTENT_CONTROLS.md`.
- [x] `textDirection` in wo-ooxml (parse + serialize) — wo-parity 2026-12-04.
- [x] List `start` value emission in numbering.xml — wo-parity 2026-12-04.
- [x] `ilvl` nesting depth (nested ol/ul projection) — wo-parity 2026-12-04.
- [x] Deep census of OO Home-tab dialogs — wo-parity 2026-12-04 (21 dialogs).
- [ ] Export-to-file expansion of Download As (formats beyond docx/html/pdf).
- [ ] Chart 3D depth rendering.

**wo-finish leftovers — all closed 2026-12-04 by the wo-refactor campaign**
(AI-HOST-CLIENT reconciled at 4de0caf7, gate/ai-roundtrip ALL PASS;
SHAPES-HOST-WRAP verified + pinned at 8a047e26; SHAPES-HOST-WRAP-IMPL was
already merged as cfcd7a53; PLUGINS-RIBBON-OPS wired to the engine plugin
registry at 57ac2e9c, plugins tab parity 100%).
Provider resolution (2026-12-04): no new litellm — the single instance at
`192.168.42.20:4000` is the AI_BASE_URL default in ai.rs; live
`/ai/generate` awaits reachability/creds for that endpoint from the VPS.

## Phase 2 — Measurement depth (harness)

- [x] Consolidate the ~30 point-probe `.cjs` scripts into the reconcile flow
      (probe-inventory.md + `reconcile --deep`) — wo-parity 2026-12-04.
- [x] 5-app command parity (the per-app per-command sweep) — wo-parity-cont
      2026-12-05: word/sheet/slide/diagram/pdf all at TOTAL gaps=0 on the wasm
      editors (React retired, all five are native wasm now).
- [ ] L2 behavior-probe coverage parity with L1 (fx covers 108 controls;
      extend to dialog-level probes); word behavioral BEH at 32/36.
- [ ] L4 fidelity scoring beyond docx rendering (sheet/slide conformance).
- [ ] Deep/dialog census for the wasm editors (word-only today) and for
      sheet/slide/pdf/visio apps.
      where they've become permanent gates.

## Phase 3 — Release engineering v1.0.0

**Status 2026-12-04: refactor backlog (below) executed by the wo-refactor
campaign — every item is DONE and gate-measured; release work remains open.**

- [x] Split `wo-docserver/src/lib.rs` — 2 854 → **341 lines** (editor-route macro
      6d8bf433 + handler extraction 254e7034; `build_router()` keeps the 61-route
      table; handlers live in `ai.rs` / `editor_docs.rs` / `render.rs` /
      `api_ext.rs` / `wopi.rs` / `collab.rs` + the route macro).
- [x] Split `wo-x2t/src/converters.rs` — **20 901 lines** into per-format modules
      `converters/{djvu,docx,epub,fb2,html,hwp,odt,ofd,pdf,presentation,rtf,
      spreadsheet,visio,xps,helpers}.rs` (9d6f7843; 439 tests green).
- [x] Split `wo-ooxml` `parser.rs`/`serializer.rs` by OOXML part into
      `parser/parts/*` + `serializer/parts/*` (e6ec9f24; 98 tests, round-trip pin).
- [x] Replace the ribbon ops 29-link `or_else` chain with an OWNED-keyed static
      `MODULES` registry (3c6e1d38; every spec control claimed exactly once,
      spec --check green).

**Phase 3 release work still open:**

- [ ] Tag v1.0.0 with changelog from conventional commits.
- [ ] Release checklist: `cargo test --workspace` → `pnpm typecheck` →
      tag → publish (doc-only CI-skip stays).
- [ ] Publish `.deb`/`.AppImage`/`.rpm` desktop builds (repo on Codeberg
      Pages; Tauri PoC → product).
- [ ] Optional: crates.io for reusable library crates (wo-common, wo-odf,
      wo-fonts, wo-renderer).

## Phase 4 — Desktop & mobile

- macOS (.dmg) and Windows (.msi) Tauri builds + signing; CI pipelines.
- Android: audit `integrations/android/`, Tauri mobile target, touch editor
  (gestures), SAF file picker.
- Offline editing: Service Worker asset cache, IndexedDB autosave +
  conflict detection, offline indicator.
- iOS later (TestFlight path documented in old roadmap, git history).

## Phase 5 — Ecosystem & enterprise

- Plugin ecosystem: manifest spec, sandboxed runtime, plugin store,
  developer docs (plugin-sdk exists; manager UI is Phase 0).
- Enterprise services (private repo): audit / SCIM / webhooks deployment,
  SSO/SAML/OIDC in identity-service.
- Self-host story: Helm chart, backup/restore docs, migration guide from
  ONLYOFF/Collabora.
- i18n completion (RTL, CJK fallback, translation platform).
- Performance: WASM bundle budget, spreadsheet virtual scrolling, per-type
  lazy editor loading, `cargo bench` suite.

## Continuous (not phased)

- Weekly security audits (cargo + pnpm) — running.
- Ops runbook maintenance (`../plan/operations-runbook.md`).
- Prod pageerror sweep + roundtrip probe after every deploy — standing rule.
- Keep AGENTS.md / arc42 docs current with reality (they are the onboarding
  path for agents and humans).

---

## ODT standard / OOXML alternative (directive 2026-12-06)

**Status: campaign `wo-odt-standard` running (director-driven, continuous).** The engine's I/O boundary inverts: ODT becomes the canonical open/save format, DOCX the alternative. The internal model stays `DocxBody` (the renderer rasterizes it); the new work is the `DocxBody<->OdfDocument` bridge in wo-x2t (which already depends on both crates), an `odt` arm in `create_document`, `Doc::to_odt()` as the default save, and the docserver/app defaulting to ODT. Done gate: `tests/parity/odt-standard-report.sh` (O1 bridge / O2 open-odt / O3 default-odt / O3a docx-alt / O4 no 5-app parity regression). After O1-O3 go green, the director finishes the roadmap remainder: export-to-file expansion, chart 3D, L4 fidelity for the non-docx editors, BEH-26/27/28/29, v1.0.0.

## Verification commands (how "done" is proven)

```sh
# ledger re-score (against live prod editor)
cd wo-test-harness/census && /usr/bin/python3 ledger/build.py
# persistence gate
cd wo-test-harness/census/ledger && NO_PROXY='127.0.0.1,localhost' \
  WO_CONVERT_URL=http://127.0.0.1:18087/api/conversion/convert \
  /usr/bin/node roundtrip.cjs        # expect: 13/13 survived
# full parity gate
WO_SERVER_DIR=../server /usr/bin/python3 census/reconcile.py \
  --check --seed-check --interactions --fx --geometry --visual --ai
```

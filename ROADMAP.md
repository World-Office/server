# World-Office Roadmap

**Rewritten:** 2026-12-04 (replaces the 2026-10-27 version, which predated the
wo-oosurface ribbon-parity campaign).
**Basis of truth:** the feature ledger (`wo-test-harness/census/ledger/`) —
542 rows scored L0–L4, re-scored 2026-11-21 against the live prod editor;
plus the ribbon-leptos parity gates (`apps/web/apps/ribbon-leptos/gate/`).
**Architecture docs:** `../docs/arc42/` (workspace) + `wo-test-harness/docs/arc42/`.

---

## Where we are (2026-12-04)

- **Feature ledger: L0 1 · L1 318 · L2 146 · L3 37 · L4 32 (542 rows)** — the single
  L0 is `dialog.link-dialog.l4`, whose L4 probe is BROKEN (browser launch failure),
  not a real gap. All former Phase-0 L0 rows are now L1 (surface present).
- **Ribbon surface parity vs OnlyOffice: COMPLETE** — wo-oosurface campaign 15/15
  tasks merged on `leptos-port` @ c1912724. Gates on merged HEAD: 10/10 tabs PASS
  (8 at 100% coverage, ins/review 93%, 0 findings, height 108 vs OO 116);
  right-click context menu (11 OO items) + sidebar (5 panels) captured and scored;
  fullframe pixel-diff 95.6% (≥90 gate); tabbar File + contextual Chart Design clean.
- **AI value path wired end-to-end in code**: `index.html` defaults
  `window.AI_BASE_URL` to same-origin; docserver serves `POST /ai/generate`
  (lib.rs:1417, ai.rs); live `editor.cloud.graphwiz.ai/ai/generate` answers
  (currently the honest "provider unreachable" until a litellm gateway is
  provisioned on the VPS — infra, not code). `gate/ai-roundtrip.sh` ALL PASS:
  wired leg lands markdown, unwired leg stays honest and does not mutate the doc.
- **Command dispatch:** gaps 0 of 214 (ok 157, err 19, DEAD 0); `cargo test --lib`
  225 green; generated ribbon spec up to date (12 tabs / 56 groups / 205 controls).
- **Persistence:** 13/13 round-trip commands survive html→docx→html verbatim
  (converter gates 10/10; wo-html 112 / wo-ooxml 66 / wo-x2t 438 green).
- **Production:** Rust docserver live behind `editor.cloud.graphwiz.ai`
  (OpenCloud/WOPI), zero pageerrors.

---

## Phase 0 — Close the ledger (the real L0 rows)

**Status 2026-12-04: closed.** Ledger re-score 2026-11-21 shows L0 = 1 and that row
is a broken probe (`dialog.link-dialog.l4`, browser launch error), not missing
surface. All previously-L0 rows are L1+:

- [x] **`insert.insert-spreadsheet`** — L1 (Insert ▸ Mehr ▸ Spreadsheet present).
- [x] **`references.dlg-bookmarks`** — L1 (bookmark dialog present).
- [x] **`plugins.plugin-manager`** — L1 (plugins dialog present).
- [x] **`statusbar.btn-doc-spell`** — L1 (statusbar toggle present).
- [x] **Backstage sections** — WO backstage now exposes Home/Layout/References/
      Collaboration as tabs (L1 each); the OO-vs-WO backstage shape decision is
      recorded in the ledger rather than as 4 L0 rows.

**Remaining honest work in this area:** recapture the broken `link-dialog-l4`
probe (harness bug, not a feature gap); L2 behavior depth on the new surfaces
belongs to Phase 2.

**Acceptance (met):** ledger L0 ≤ 4 — currently 1 (broken probe). Roundtrip 13/13.


## Phase 1 — Converter residuals & documented ceilings

**Status 2026-12-04: partially closed by wo-finish campaign (9/13 tasks merged).**

- [x] `w:sdt` docx emitter — see `../plan/CONTENT_CONTROLS.md`.
- [ ] `textDirection` in wo-ooxml (parse + serialize).
- [ ] List `start` value emission in numbering.xml (ceiling today).
- [ ] `ilvl` nesting depth (flattened today — round-trips as flat list).
- [ ] Export-to-file expansion of Download As (formats beyond docx/html/pdf).
- [ ] Chart 3D depth rendering.
- [ ] Optional: deep census of OO Home-tab dialogs (completes dialog
      inventory for the formatting cluster).

**wo-finish leftovers (4 ready tasks, campaign parked):** `AI-HOST-CLIENT`
(work sits on local branch `tf/AI-HOST-CLIENT`, largely superseded by the
WIRING-AI-ROUNDTRIP work now on leptos-port — decide merge-or-drop),
`SHAPES-HOST-WRAP` (wrap impl actually merged as cfcd7a53; the task's own
attempt turn-capped — verify and close), `SHAPES-HOST-WRAP-IMPL` (merged),
`PLUGINS-RIBBON-OPS` (agent produced 0 commits — re-dispatch or drop).
Plus infra: provision a litellm gateway on the VPS (or set `AI_BASE_URL`)
so the live `/ai/generate` round-trips real completions.

## Phase 2 — Measurement depth (harness)

- [ ] L2 behavior-probe coverage parity with L1 (fx covers 108 controls;
      extend to dialog-level probes).
- [ ] L4 fidelity scoring beyond docx rendering (sheet/slide conformance).
- [ ] Deep/dialog census for React editors (word-only today) and for
      sheet/slide/pdf/visio apps.
- [ ] Consolidate the ~30 point-probe `.cjs` scripts into the reconcile flow
      where they've become permanent gates.

## Phase 3 — Release engineering v1.0.0

**Status 2026-12-04: not started. Architecture note first — see the refactor
suggestions below; `wo-docserver/src/lib.rs` is now ~1 540 lines and should be
split BEFORE adding more surfaces (AI/collab/editor-docs already live in
sibling modules).**

- [ ] Tag v1.0.0 with changelog from conventional commits.
- [ ] Release checklist: `cargo test --workspace` → `pnpm typecheck` →
      tag → publish (doc-only CI-skip stays).
- [ ] Publish `.deb`/`.AppImage`/`.rpm` desktop builds (repo on Codeberg
      Pages; Tauri PoC → product).
- [ ] Optional: crates.io for reusable library crates (wo-common, wo-odf,
      wo-fonts, wo-renderer).
- [ ] Split `wo-docserver/src/lib.rs` (**2 854 lines** — was 113 KB/1 500+ in the
      old roadmap) further: handlers for documents/pages/save/lock/collba-SSE
      still live inline; only router wiring is in `build_router()` (lib.rs:1404–1537)
      with domain handlers already in `ai.rs` / `editor_docs.rs` / `render.rs` /
      `api_ext.rs` / `wopi.rs` / `collab.rs`.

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

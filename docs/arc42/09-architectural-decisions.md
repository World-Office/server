# 09 — Architectural Decisions

> arc42 §9 · ADRs for the Rust cloud & AI platform (R-series) and frontend
> (F-series), newest first.
> **Revision:** 2026-11-28 · Status: ✅ implemented (as reference) · 🔶 partially ·
> superseded-by noted

---

## ADR-F6 · `Doc::layout()` is init-only; make that a type, not a comment

- **Status:** 🔶 decided 2026-11-28 — the hazard is real today (verified:
  a post-edit call re-lays the pristine file bytes and the view goes white);
  the type-level fix is proposed, not yet applied.
- **Context:** `wo_renderer_wasm::layout_document` reads the *original* file
  bytes from `DOC_STORE`, not the edited model. `ribbon::engine::Doc::layout()`
  wraps it, so it is correct exactly once — at open, before any edit. After
  an edit it returns the blank/original layout and **clobbers the engine's
  layout cache**: `woProbe("lines")` had to be changed to stash the boot
  layout for this reason. The only guard is a doc comment. Likewise
  `const PAGE: (&str, &str, f32) = ("A4", "portrait", 72.0)` is shared by
  every layout-returning call — a documented ponytail, correct for one
  document with fixed page setup, wrong the day page-size controls ship.
- **Decision:** (1) Split the lifecycle in the type: `Doc::open` returns an
  `OpenedDoc` that *owns* the one `boot_layout()` call; `into_doc()` yields
  the `Doc` used for editing, which has **no** `layout()` method. A
  post-edit relayout is then a compile error instead of a white screen.
  (2) Replace `PAGE` with a `PageSetup` value read from the document at open
  (the engine already parses sectPr) and carried on `Doc`; layout-returning
  calls take it from there. Stays a constant until page-size controls land —
  but it lives in one named place with an access path.
- **Consequences:** FOR — a whole bug class disappears at compile time; the
  `BOOT_LAYOUT` stash becomes unnecessary (the `OpenedDoc` keeps the boot
  count). AGAINST — `lib.rs` boot and `engine.rs` tests change signature;
  `PageSetup` is plumbing without a UI consumer until the Layout tab is
  wired. Both steps are behaviour-preserving and gate-guarded (`editor.cjs`,
  `docurl.cjs` assert the boot line counts).
- **Cross-ref:** `ribbon/engine.rs` (`Doc::layout` :37, `PAGE` const),
  `lib.rs` (`BOOT_LAYOUT`, boot match), `core/crates/wo-renderer-wasm/src/lib.rs`
  `layout_document` :1325; ADR-F2.

## ADR-F5 · Panel state: `thread_local!` registries are a known debt —
## migrate to context, do not add more

- **Status:** 🔶 decided 2026-11-28 — tolerated where it exists (4 modules:
  font, find_replace, tools, view), not to be extended.
- **Context:** A Leptos signal can only be created inside the reactive tree,
  but `exec` runs from the bus `Effect` in `lib.rs`. Each panel therefore
  stores its signals in `thread_local! { static OPEN: Cell<Option<RwSignal<_>>> }`
  set at `Panel` mount, and `exec` answers `Err("panel not mounted")` when
  the `Option` is `None`. It works and is honest, but: every module repeats
  the registry + the not-mounted dance (measured: 3× in find_replace, 2× in
  font and view); the state is untyped and unreachable from tests without a
  mounted panel; and `rustc` cannot prove the panel is mounted.
- **Decision:** Do not add new registries. New panel state goes into
  `ribbon::ops::Ui` (a `Copy` struct, already the one thing modules may
  touch) as an explicit field, so the compiler enforces the dependency and
  `lib.rs` constructs it once. Existing registries migrate opportunistically
  when their module is next touched — behaviour-preserving, gate-guarded.
- **Consequences:** FOR — panel dependencies become types; `exec` signatures
  state what they need; fewer `Option`s at call sites. AGAINST — `Ui` grows
  a field per panel (a flat struct, one document); the first migration
  touches `lib.rs` and the module together.
- **Cross-ref:** `ribbon/ops/mod.rs` (`Ui`), `ribbon/ops/{view,find_replace,font,tools}.rs`
  (`thread_local!` blocks); ADR-F2.

## ADR-F4 · The `#status` line is a contract — gates read it, never a log line

- **Status:** ✅ decided 2026-11-28 — describes what the 14-gate battery already
  enforces; codified so refactors treat status texts as an API.
- **Context:** Every command ends in exactly one of three status shapes:
  `<cmd> ok`, `<cmd> failed — <reason>` (lib.rs prefixes the second for a
  module `Err`), or `<cmd> (not an engine op yet)`. The gate probes assert
  ≈160 of these strings (`gate/*.cjs`), including the *honest Err* texts
  ("the engine has no text-offset replace op"). `woProbe("runfmt")` and
  `woProbe("dark")` cross-check the claim against the engine's own state, so a
  wrong status is caught twice: by the string and by the pixels.
- **Decision:** Status texts are frozen — they change only with the gate that
  asserts them, in the same commit. Refactors restructure code, not strings.
  A new command ships with its gate regex in the same change.
- **Consequences:** FOR — zero-cost assertion surface, no test-only hooks.
  AGAINST — the strings are load-bearing and brittle to re-wording; there is
  no typed status model. A typed `Outcome` enum is a *future* option only if
  gates move to `woProbe`-style probes first.
- **Cross-ref:** `src/lib.rs` (dispatch effect), `gate/*.cjs`,
  `ribbon::ops::*::exec` Err texts; ADR-F1 parity gate.

## ADR-F3 · Ops modules own commands BY NAME and answer BEFORE the engine

- **Status:** ✅ decided 2026-11-28, implemented — all 17 modules expose
  `pub const OWNED`; `lib.rs` asks `ribbon::ops::exec` first, the engine is
  the fallback; `ops::tests::only_sanctioned_names_shadow_the_engine` holds.
  Amended 2026-11-29 (campaign 2a): a module is one per INDEPENDENTLY
  BUILDABLE feature — a ribbon area, or a slice of one (`para_deco`,
  `para_text`, `marks` split Home > Paragraph) — not one per area.
- **Context:** Dispatch was engine-first, so a module could never answer a
  name the engine also claims. The audit (2026-11-28) found the generator
  emitting control IDS instead of the `onChange` commands, which left the
  whole Home > Font group dead — and `font.rs`'s richer statuses (`20 pt`,
  `Aptos — no embedded face…`) were unreachable even once the generator was
  fixed, because `commands.rs` claims `fontSize` even with NO value.
- **Decision:** (1) Every module exposes `pub const OWNED: &[&str]` and
  answers only those names. (2) `lib.rs` dispatches MODULES FIRST for owned
  names, engine second, honest `Err`/`(not an engine op yet)` otherwise.
  (3) A module may own a name the engine also applies ONLY if listed in
  `ops::tests::ENGINE_OVERLAP` with a reason (`font` ×4, `paragraph`
  `lineSpacing`); a test fails on any other shadowing and on stale entries.
  (4) Panels call the engine directly (`ui.doc().exec`, `.structure`,
  `.relayout`) — the module→engine call, not the bus — so the swatch keeps
  its own honest status (rendered vs stored).
- **Consequences:** FOR — ownership is data; the status names the command
  that ran (TS contract); one test pins the only sanctioned overlaps.
  AGAINST — `Ui.cmd` (the bus) was never read by any module and is gone;
  a panel that needs it re-adds it with a reason.
- **Cross-ref:** `ribbon/ops/mod.rs` (`exec`, `tests`), `lib.rs` dispatch,
  `ribbon/commands.rs` (engine domain), `tools/gen-ribbon-spec.mjs`
  (`onChangeCommand`), ADR-F2, ADR-F4.

## ADR-F2 · One command bus, one landing point, generated spec — the
## port's three load-bearing invariants

- **Status:** ✅ decided 2026-11-28 — records the shape the 8-module campaign
  and the 20/20 gate battery were built on, so it is kept under refactoring.
- **Context:** The port is ≈8.1 k LOC (36 % generated `spec.rs`/`icons.rs`).
  Three properties held through every module landing and are what the gates
  actually exercise: (a) a single `RwSignal<Option<Cmd>>` bus consumed in
  one `Effect` (`lib.rs`), which is the only writer of the page view
  (`editor::PageView::refresh`); the command is `set(None)` *before*
  dispatch — re-entrant dispatch on a read-and-written signal is a stack
  overflow. (b) The engine is called by plain Rust fns in the same wasm
  module (23 `wo_renderer_wasm::` entry points) — no JS glue, no bridge.
  (c) The ribbon is data: `word-ribbon.ts` → `gen-ribbon-spec.mjs` →
  `spec.rs`; `--check` fails CI on a stale file.
- **Decision:** Keep (a)(b)(c) as invariants. Consequences for new code:
  new behaviour = a new `exec` arm + a gate; never a second signal path to
  the canvas; never a hand edit to `spec.rs`/`icons.rs`.
- **Consequences:** FOR — one place to reason about document changes;
  rust-verified parity with the TS spec; engine bugs surface as `Err`, never
  as silent no-ops. AGAINST — the bus `Effect` in `lib.rs` is becoming a
  god function (open doc, boot status, dispatch); `thread_local!`
  registries per panel are the price of signals-outside-the-tree
  (see F5).
- **Cross-ref:** `lib.rs` (bus + dispatch), `editor.rs::PageView::refresh`,
  `tools/gen-ribbon-spec.mjs`, `core/crates/wo-renderer-wasm`; ADR-F1.

## ADR-F1 · Editor chrome: Rust → wasm with Leptos

- **Status:** ✅ decided 2026-11-25 for the PoC — 🔶 production migration not
  started — ⚠️ 2026-11-27: the React chrome was **removed from the repo**
  (the `*-react` apps, editor-shell, collaboration-react, admin-panel, the
  tracked frontend-dist); prod/staging serve the last staged bundle until the
  Leptos UI lands
- **Context:** Editor chrome is ≈39 k LOC React/TypeScript (packages/editor-
  common/src/ribbon/* + apps/web/apps/documenteditor-react), inherited via
  OO-clone → Python rewrite → a 2026 react-port. React was *never* chosen by
  ADR; the build ships 17.30 MB: JS 13.59 MB (Monaco + its TypeScript worker
  ≈9.9 MB of it) plus wasm 3.46 MB. Ribbon parity gate: ONLYOFFICE golden
  Home tab is 2 rows / 12
  groups; current World-Office ribbon regressed to 4 rows / 25 groups
  (wo-test-harness/census/layout-diff.py). The editing engine is already Rust
  → wasm (core/crates/wo-renderer-wasm, ≈45 exports). PoC
  apps/web/apps/ribbon-leptos (Leptos 0.8.23 + trunk 0.22.2) proves the
  ribbon can be rendered by Rust/wasm with the same wasm-bindgen toolchain as
  the engine (engine pins 0.2.118; PoC uses 0.2.130 — merged workspace needs
  `[tools] wasm-bindgen = "0.2.118"` in Trunk.toml). Sizes — bare scaffold
  (commit d75e59d91): wasm 145182 B raw / 58168 B gzip + JS 29967 B raw /
  6192 B gzip, ≈64 KB gzip for the whole UI runtime, vs 1.04 MB vendor JS
  chunk in the React build; full Home tab spec in Leptos (MEASUREMENTS.md,
  regenerated by gate/measure.sh): wasm 196248 B raw / 77143 B gzip + JS
  33650 B raw / 6627 B gzip, ≈84 KB gzip; layout parity: OO 2 rows/12 groups
  vs WO 2 rows/8 groups → LAYOUT_OK=1 (PASS). IME: Rust/wasm UI receives
  composition
  ONLY via a real editable element; PoC's hidden <textarea> bridge passed a
  full composition session (Chrome DevTools Protocol: Input.imeSetComposition
  / Input.insertText produced 'にほん' mid-composition, committed '日本語');
  synthetic DOM events cannot do this.
- **Decision:** Adopt Leptos (Rust → wasm, real DOM + CSS) as the target for the
  editor chrome; keep core/crates/*, wo-renderer-wasm and docserver unchanged;
  replace React chrome incrementally (ribbon first, then dialogs/panels, then
  canvas host) with a hidden textarea/contenteditable bridge as a permanent
  component for IME and caret. Assessed options from docs only (not
  prototyped): keep React/TS (two live editing engines, ≈9.9 MB Monaco,
  39 k LOC chrome, ribbon 4 rows vs 2); egui 0.37 (immediate-mode, paints
  own pixels to canvas via WebGL/wgpu — no DOM/CSS so parity gate cannot
  score it; IME needs same hidden-textarea bridge); Yew 0.23 (virtual-DOM,
  React-like, CSR/SSR by Cargo features); Dioxus 0.7 (RSX + hooks, virtual
  DOM, React-like; 0.8 in alpha); Slint 1.19 (desktop-first, own markup and
  renderers, web via WebGL/Canvas2D — not DOM); iced 0.14 (Elm architecture,
  wgpu/web renderers — not DOM).
- **Consequences:** FOR — one language/toolchain end-to-end for UI + engine;
  UI runtime tens of KB instead of MB of vendor JS; ribbon geometry lives in
  CSS and is gated against ONLYOFFICE golden; Monaco/TipTap duplication
  disappears once hosts are ported; no JS build toolchain for UI. AGAINST —
  rewrite ≈39 k LOC React (dialogs, Monaco-based command field); Leptos 0.8 →
  0.9 API churn risk; smaller talent pool; accessibility and IME depend on
  hidden-textarea bridge; parity must be re-proven tab by tab. Supersedes
  ADR-R9 for the editor UI and records the unrecorded React choice as
  superseded. 🔶 Open: the React canvas host's text-input path
  (apps/web/apps/documenteditor-react/src/components/CanvasEditor.tsx) is not
  inspected yet — IME/caret bridging for the canvas host rests on the ribbon
  PoC's textarea bridge alone.
- **Cross-ref:** apps/web/apps/ribbon-leptos/README.md and MEASUREMENTS.md;
  wo-test-harness/census/layout-diff.py; core/crates/wo-renderer-wasm;
  packages/editor-common/src/ribbon/specs/word-ribbon.ts; ADR-R9; af
  campaign config/leptos1.

## ADR-R9 · The entire stack is superseded by the Stoic Python rewrite

- **Status:** ✅ decided 2026-08-19 (outcome recorded here) — 🔶 editor UI:
  superseded by ADR-F1 (2026-11-25); the Python rewrite itself was
  decommissioned 2026-10-14 (see AGENTS.md)
- **Decision:** no new cloud/AI work on the Rust platform; the canonical
  product is `server-py` (FastAPI docserver + OCIS). The Rust stack remains
  as **reference** for migration/enterprise.
- **Cross-ref:** Python arc42 ADR-001 (discard cathedral), ADR-007 (agentic
  control plane).

## ADR-R1 · axum + tokio + tracing for all Rust services

- **Status:** ✅
- **Context:** 8 microservices needed a uniform async web stack with
  observability.
- **Decision:** single-stack rule: axum (routing) + tokio (async) + tracing
  (logs/spans) everywhere.
- **Consequences:** uniform conventions; `RUST_LOG` + Tempo traces for free.

## ADR-R2 · Storage = SQLite metadata + disk blobs

- **Status:** ✅
- **Context:** file service must be simple and self-hosted.
- **Decision:** `files` table metadata + blob files on disk; REST CRUD;
  no DB server, no object store.
- **Consequences:** only storage service reached "fully implemented" status;
  easy ops, tiny footprint.

## ADR-R3 · CRDT collaboration via diamond-types `ListCRDT`

- **Status:** ✅
- **Context:** real-time co-editing must converge without an OT server.
- **Decision:** use the mature `diamond-types` CRDT in
  `coauthoring-service`; WebSockets for transport; SQLite for session
  metadata; ephemeral broadcast channels.
- **Consequences:** convergence delegated to a proven library; presence +
  annotations layered on top. (Python rewrite later hand-rolled its own RGA
  — different substrate, same rationale.)

## ADR-R4 · MCP via `rmcp` + REST mirror + plugin child processes

- **Status:** ✅
- **Context:** AI agents need an open, tool-based protocol; plugins should
  be third-party-loadable.
- **Decision:** implement `rmcp` server trait with 14 built-in tools;
  mirror as HTTP REST (`/api/tools`, `/api/tools/:name/call`) for
  browser clients; spawn plugin tool servers as isolated child processes
  from `MCP_PLUGIN_CONFIG`.
- **Consequences:** agents + browsers share one tool surface; isolation for
  untrusted plugins.

## ADR-R5 · AI chat = config-managed passthrough proxy (POST/response)

- **Status:** ✅ (2026-06-26 actual implementation; original SSE-engine spec rejected)
- **Context:** the original spec proposed 13 provider classes + SSE
  streaming; that was over-engineered for the need.
- **Decision:** `/docservice/ai` forwards the client's request
  {url, method, body, headers} to any configured provider; providers
  managed via `GET/PUT /admin/api/v1/ai/providers`; keys masked in
  responses; settings: timeout/CORS/proxy URL.
- **Consequences:** tiny, simple, vendor-agnostic; no streaming UX.
  (Superseded for agents by the Python AgentRunner + MCP-stdio.)

## ADR-R6 · Retain the OnlyOffice-derived Node.js document server

- **Status:** ✅ (then) / 🔶 (now reference)
- **Context:** the docservice surface (DocBuilder conversion + AdminPanel)
  was large and OnlyOffice-compatible.
- **Decision:** keep `services/server` (Node.js, 189 files) alongside Rust —
  an acknowledged polyglot exception with its own linting/CI.
- **Consequences:** richer docservice features; the only Node.js surface in
  a Rust cloud; removed for good in the Python rewrite.

## ADR-R7 · Nightly Rust in CI (stable ICE workaround)

- **Status:** ✅
- **Context:** stable 1.94.1 hits an internal compiler error on
  `wo-pdf`/`wo-webdav`.
- **Decision:** `rust-toolchain.toml` = nightly for CI; stable for releases;
  wo-pdf/wo-webdav excluded from fmt/clippy on stable.
- **Consequences:** works, but a recurring friction point (an input to
  ADR-R9's rewrite).

## ADR-R8 · Protocol crates as standalone libraries (wo-wopi, wo-webdav)

- **Status:** ✅
- **Context:** WOPI/WebDAV contracts should be testable independently and
  reusable by web/desktop/services.
- **Decision:** `wo-wopi` (handlers/models/server/storage) and `wo-webdav`
  as crates; `wo-docserver` is a thin service wiring wo-wopi to
  `WOPI_HOST_URL`.
- **Consequences:** protocol logic unit-testable; the docserver stays thin.

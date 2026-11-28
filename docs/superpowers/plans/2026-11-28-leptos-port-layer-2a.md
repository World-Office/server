# Leptos port — layer 2a: render what the model already has

**Date:** 2026-11-28 · **Branch:** `leptos-port` (base `d6c03a1f`) · **Executable form:** agentflow campaign
`wo-leptos-2a` (`~/git/agentflow/config/wo-leptos-2a/`, launcher `~/git/agentflow/state-wo-leptos-2a-launch.sh`)

## Why

The port has three layers; layer 1 (ribbon wire-up: 194 controls, 0 dead, 0 no-dispatch, honest reasons) is
complete. The sweep measured layer 2 (engine ops) at ~35 %: 68 of 194 controls do something, 58 answer an honest
engine-gap error, 68 are "not available". The biggest cluster is **"the model has it, the editor neither wires nor
renders it"**: `DocxRun.highlight`, `num_id`/`ilvl` (lists), `DocxParagraphProperties.shading`/`borders`/`ilvl`/
`bidi`, `apply_structure_op`'s `set-text-direction-*` arms — stored, never painted. Lists are the proof: the
structure gate XFAILs "the bullet glyph is not rendered — the layout ignores numId/ilvl".

## What (12 tasks, one module file each)

| Task | Module (host) | Engine | Gate | Depends on |
|---|---|---|---|---|
| HIGHLIGHT-RENDER | `ops/font.rs` (status) | `LaidOutChar.highlight` + painter fill | `highlight`, `font.cjs` XFAIL→PASS | — |
| LIST-RENDER | — | list indent per `ilvl`, marker per list paragraph (`• ◦ ▪`, `N.`, `☐`), painter | `list-render`, `structure.cjs` | HIGHLIGHT-RENDER |
| PARA-DECO | `ops/para_deco.rs` (shading, borders panels) | `apply_para_formatting` keys `shading`/`borders`; paragraph fill + border lines | `deco` | LIST-RENDER |
| MARKS | `ops/marks.rs` (toggleNonprinting) | `SHOW_MARKS` flag + `set_show_marks` export; `·` / `¶` overlay | `marks` | PARA-DECO |
| PARA-TEXT | `ops/para_text.rs` (changeCase, multilevelList, setTextDirection) | `apply_structure_op` arms `change-case-*`, `list-level-*` | `text-ops` | LIST-RENDER |
| NAVIGATION | `ops/navigation.rs` (pane) | `pages_to_layout_json`: `outlineLevel`, `text` per paragraph | `navigation` | — |
| MULTIPAGE | `ops/multipage.rs` (+ `view.rs` visibility) | — | `multipage` | — |
| THEME | `ops/theme.rs` (`data-theme`, persisted) | — | `theme` | — |
| RULER | `ops/ruler.rs` (margins, ticks, caret indent markers) | — | `ruler` | — |
| FORMAT-PAINTER | `ops/clipboard.rs` (copyStyle) | — | `format-painter` | — |
| DISPLAY-MODE | `ops/review.rs` (displayMode → editing/reviewing/viewing) | — | `display-mode` | — |
| REGISTER | `gate/register.json`, README, ADR-F3 wording | — | `sweep` | all |

The painter chain (HIGHLIGHT → LIST → DECO → MARKS) is serialized by deps because all four edit
`render_page_to_canvas`; everything else runs in parallel on disjoint files.

## Bootstrap (done, before the campaign — so no task edits a shared file)

1. `11071ca0` — seven **stub modules** own today's honest Err arms byte-for-byte (`multipage`, `theme`, `ruler`,
   `navigation`, `para_deco`, `para_text`, `marks`), registered in `ops/mod.rs`; each carries its own
   `status_texts_are_honest` test. Sweep register unchanged, 7/7 gates green.
2. `d6c03a1f` — **`Doc::relayout()`**: the live layout JSON of the edited model without touching it (the engine's
   `layout_document_and_return_json` as an export). `Doc::layout()` is init-only (pristine bytes → blank view) and
   `apply_formatting(h, "{}")` clears the selection — neither usable by a polled ruler / navigation pane.

Stylesheets load the conflict-free way (`include_str!` + `<style>` inside the module's Panel) — `index.html` is
out of scope.

## Accept chain (per attempt)

engine tasks: `cargo fmt -p wo-renderer-wasm --check` + clippy wasm → host: fmt, clippy (all-targets + wasm32),
`cargo test --lib` → the task's own gate(s) → `editor.sh` + `group.sh` (+ the module gates the task can break).
`gate/sweep.sh` is never in an accept chain (every task moves the register counts); REGISTER re-measures it once.

Full battery afterwards: `~/git/agentflow/state-wo-leptos-2a-verify.sh` (refuses while the orchestrator is alive;
runs the 19 base gates + the 11 new ones + the engine crate checks).

## Invariants (also in tasks.json `_meta.invariants`)

- Never fake an op; `Ok` is TRUE, deferred parts are named in the status parenthetical.
- `#status` texts change only with the gate that asserts them (ADR-F4).
- Pixel truth = `getImageData` in the page; layout truth = DOM geometry / layout JSON; never whole-canvas equality.
- `ui.doc().relayout()` for the live layout; prove the gate bites before committing.

## Operator notes

- Launch: `~/git/agentflow/state-wo-leptos-2a-launch.sh run` (log `/tmp/wo-leptos-2a-run.log`, PID
  `/tmp/wo-leptos-2a.pid`); `status`, `resume`, `stop` (destructive mid-flight — salvage recipe in the launcher
  header), `kill` (last resort).
- Merges land on `leptos-port`; keep it clean while the campaign runs (experiments in a scratch worktree).
- Promotion: after the battery is green, `git -C server merge --ff-only leptos-port` → the demo auto-deploys `main`
  within 5 min.

## After 2a (roadmap, unchanged)

3a docx save/export (`serialize_document` exists, unexposed) → 2b (comments, track changes, headers/footers,
images/shapes) → 3b WOPI load/save against the docserver → flip prod `/word/`.

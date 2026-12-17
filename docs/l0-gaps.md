# L0 gap verdict — the two rows X-L0-PROBE proved missing, wired (X-L0-WIRE)

Campaign `wo-l0-gaps`, task X-L0-WIRE, 2026-12-17, base `bb85ff66a` (leptos-port, the
X-CTX-WIRE merge). Measured truth this note answers to: the harness's
`census/census/census-l0-acts.json` (X-L0-PROBE, local build @ `bb85ff66a`, wasm 7,736,276 B)
— both L0 rows recorded `unreachable-with-reason`: *206 live controls over 11 tabs + 16
`#ctx-menu` items, `/convert/i` hits 0; `#statusbar` ships 9 items, no multiple-pages item.*

**The rule of this note:** the probe decides. A row the probe shows is a REAL gap (the OO
surface exists, the editor neither ships it nor has it elsewhere) is IMPLEMENTED here; a row
the probe shows is NOT a gap is recorded as a divergence and left alone. Both rows were real
gaps; both are wired. Two things in the task brief did not match the measured OO surface and
are recorded below as divergences (§4) rather than built.

## 1. What shipped (2 rows)

| Ledger row | OO surface (census-oo.json, DocumentServer 9.4 @ 1600×1000) | WO surface after this task |
|---|---|---|
| `table.convert-text-to-table` | Insert ▸ Table ▾ "Convert Text to Table" (`TextToTableDialog`) | Insert ▸ Table group `#convert-text-to-table` ("Convert Text to Table ...", the dialog launcher next to the picker — the References tab's `Caption ...` pattern) → the ONE shell's `#dialog-text-to-table` → the engine structure op `convert-text-to-table` |
| `statusbar.status-btn-multiple-pages` | a 24×24 status-bar button, icon `btn-multiple-pages`, label "Multiple pages" (`opens: none`; at x=1206, left of `btn-zoom-topage`) — the status-bar twin of the View tab's "Multiple Pages" (`asc-gen933`, same icon) | `#status-btn-multiple-pages` ("Mehrere Seiten"), left of `#status-fit-page`, pressed state `aria-pressed` — dispatches the bus command `toggleMultiplePages` |

### a. `table.convert-text-to-table` — engine half (`core/crates/wo-renderer-wasm/src/ops/text_to_table.rs`)

One op in a new `ops` family (`text_to_table`, `ops::dispatch` → `FAMILIES`), plus the
dialog's preview export:

* `convert-text-to-table` takes the host's JSON
  `{separator: paragraphs|tabs|semicolons|other (+custom), columns?, autofit: fixed|contents|window, width_twips?}`
  and replaces the body paragraphs the selection touches with ONE `w:tbl` (a bare caret =
  its paragraph — Word's rule; OO disables its menu item without a selection, the ribbon
  button has no disabled state, and the dialog's note says what will convert).
  * `paragraphs` + `columns: N` — every paragraph is one cell, N per row, the last row
    padded (Word's "Separate text at: Paragraphs" + "Number of columns").
  * a character separator — every paragraph is a ROW, its runs split at the separator with
    the run formatting travelling with the text; the column count is the widest row unless
    `columns: N` is given, which pads short rows and folds a long row's tail into its last
    cell with the separators restored (no text is lost). `columns` is capped at OO's
    spinner maximum (63).
  * `autofit: "fixed"` + `width_twips: W` writes `w:tblW` = N × W, a `w:tblGrid` of equal
    `w:gridCol`s and every cell's `w:tcW`; `"fixed"` without a width ("Auto") and
    `"window"` leave the table unsized (the layout fills the content box with equal
    columns — its one table layout); **`"contents"` is an honest `Err`**: the layout cannot
    size columns to contents, and the rule is that a command the engine cannot do reports
    `Err`, never a no-op.
  * Refuses, touching nothing: a malformed value, an unknown separator/autofit, a column
    count over 63, a selection that spans a table cell or a non-paragraph block (an image).
  * Never invents a model field the serializer would drop (`raw_tbl_grid` is the model's
    grid representation). A run carrying fields, revisions, bookmarks, comment anchors,
    drawings, math or footnote/image rids is atomic — a separator inside it does not split.
  * Canonical mutate shape: `push_history` → splice → the caret parks in the first cell;
    the caller stores and re-lays out. ONE undo step gives the paragraphs back. A table
    that ends the body gets its trailing empty paragraph (OOXML wants one).
* `text_to_table_shape(doc_handle, value)` (re-exported at the crate root like the other
  feature exports) → `{"rows","cols","paragraphs"}`: the table the op WOULD build — the
  same parser and plan as the op, so the dialog's Rows field, the status line and the model
  cannot disagree. Read-only.

### b. `table.convert-text-to-table` — ribbon half (`apps/web/apps/ribbon-leptos/src/ribbon/ops/text_to_table.rs`)

* `convertTextToTable` is the module's one owned command (`ops::MODULES`); the Insert tab
  gains `#convert-text-to-table` in `spec.rs` **and in its TypeScript source of truth**
  (`packages/editor-common/src/ribbon/specs/word-ribbon.ts` — 217 controls; the pinned
  count in `spec.rs`'s `matches_ts_source_of_truth` moved 216 → 217;
  `node tools/gen-ribbon-spec.mjs --check` is up to date, the hand comment lives in the TS).
* The dialog is the ONE shell (`ribbon::dialog`) titled "Convert Text to Table" with OO's
  three sections: **Table Size** (Columns spinner 1–63, Rows computed and read-only like
  OO's disabled spinner), **Autofit Behavior** (Fixed column width + its cm field where the
  empty value is OO's "Auto" / Autofit to contents / Autofit to window), **Separate Text at**
  (Paragraphs / Tabs / Semicolons / Other + the one-character field). The prefill suggests
  the separator the selection holds (tabs beat semicolons beat paragraphs — the React-era
  dialog's rule), the note names what will convert ("N paragraph(s) will convert", "…
  nothing is selected, so the caret's paragraph" for a bare caret).
* OK dispatches the ENGINE op with one composed JSON (`Doc::structure_value`); the status
  is `convertTextToTable ok (R×C table from P paragraph(s), <separator>)`. Every refusal —
  a bad field, the viewing mode, autofit-to-contents, a selection spanning a table — is
  the honest `convertTextToTable failed — <reason>` and the dialog stays open. The DOM
  open (`dialog::open`) is the `#[cfg(target_arch = "wasm32")]` half of the house twin
  pair (`page_setup.rs`'s `finish_apply` idiom): host tests exercise the prefill and the
  engine, the browser probe below exercises the shell.

### c. `statusbar.status-btn-multiple-pages` (`apps/web/apps/ribbon-leptos/src/ribbon/statusbar.rs`)

* `#status-btn-multiple-pages` (`.sb-btn`, title/aria-label "Mehrere Seiten") sits where
  OO's does — left of fit-page. It is a ribbon button like its siblings: `fire(...)` puts
  the command on the bus, so the status line and the ribbon agree by construction. The
  command is `toggleMultiplePages` — the Draw tab's owned toggle (`ops::multipage`), the
  ONE bus command that turns the two-page grid OFF again (the View tab's `multiplePages`
  is on-only: no off dispatch, so a button on it could never show an honest pressed →
  unpressed cycle).
* The pressed state is `ops::multipage`'s own state, never the button's: a new
  `multipage::multi_revision()` signal (`sidebar::zoom_revision`'s pattern — created by
  whoever asks first) is bumped on every state change and tracked by an `Effect` in the
  status bar; `StatusBar` mounts BEFORE `ops::Panels` (`lib.rs`), so a direct read of the
  module's state signal at mount would be `None` and never subscribe. The 1 s tick re-reads
  it too. `multi_signal_opt()` exposes the state (`ops::view::zoom_signal_opt`'s pattern).
* `.sb-btn[aria-pressed="true"]` is styled exactly like the ribbon's pressed `.btn` — the
  one `index.html` rule and the four `ops-theme.css` theme variants gained the `.sb-btn`
  selector.

## 2. Proof — measured on a LOCAL build, not prod

* `cargo test --lib` (ribbon-leptos): **369 passed** (was 358 before this task; +11):
  * `ribbon::ops::text_to_table::tests::*` (10) — ownership is the one command; the
    prefill refuses without the panel (never a fake ok); `compose` validates the fields
    (OO's empty custom separator, the 1–63 column range, the cm range, cm → twips);
    separator detection; and the real thing through the engine on a `Ui`: a selected
    semicolon paragraph becomes a 1×2 table with the text intact, the status names the
    shape, the caret sits in the first cell and ONE undo gives the paragraph back; a bare
    caret converts its paragraph; tab and custom separators split/fold
    (`a\tb\tc` with Columns 2 → `a | b\tc`); the engine's refusals surface verbatim and
    touch nothing; a fixed width lands as `w:tblW` + `w:tblGrid` + `w:tcW`; the op is
    reachable under the family's name.
  * `ribbon::statusbar::tests::multiple_pages_button_is_unpressed_without_the_multipage_panel`.
* `cargo test -p wo-renderer-wasm --lib text_to_table`: **10 passed** — the plan (both
  separators, padding, folding with the separator restored, consecutive separators = empty
  cells), the spec parser's refusals, `split_paragraph` (formatting travels, marker runs
  stay atomic), `cell_rows`' fold, `width_facts`, and the selection → block range
  (consecutive body paragraphs only).
* `node tools/gen-ribbon-spec.mjs --check`: up to date (12 tabs, 56 groups, 217 controls).
* `cargo clippy --workspace --all-targets -- -D warnings`: 0 errors (one
  `field_reassign_with_default` in the new engine module was the only lint, fixed).
* `gate/l0-wire-probe.cjs` — the targeted re-probe, run through the house helper
  (`bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/l0-wire-probe.cjs`,
  which trunk-builds the worktree and serves `dist/` on a private 127.0.0.1 port; the probe
  refuses any non-local URL). Real gestures on the built editor, two byte-equal
  `woProbe('model')` baselines before each act, the verdict is the engine's with the exact
  effect; **PASS**, 0 page errors, final reload byte-identical to the boot model:
  * convert, act A — `alpha;beta` typed with real keys, `#select-all`, tab:insert,
    `#convert-text-to-table` → `#dialog-text-to-table` opens prefilled **semicolons /
    columns 2 / rows 1**; `#dialog-ok` → status `convertTextToTable ok (1×2 table from 1
    paragraph(s), semicolons)`, the model became `T[1×2]{alpha|beta} P("")`, the dialog
    closed; ONE Ctrl+Z → `P("alpha;beta")` (byte-equal to the pre-act body).
  * convert, act B — the refusal: bare caret → dialog → "Autofit to contents" → OK:
    status `convertTextToTable failed — the engine's table layout sizes every column
    equally — autofit to contents is not available`, the dialog STAYS open, the model is
    byte-unchanged; Cancel closes it.
  * convert, act C — Other `;` + Columns 1 → OK: `T[1×1]{alpha;beta}` (the tail folds, the
    separator restored); status `… ok (1×1 table from 1 paragraph(s), other)`; undo restored.
  * statusbar — `#statusbar` now ships **10 items** […, `status-btn-multiple-pages[btn]:Mehrere
    Seiten`, `status-fit-page[btn]`, …]; the click → status `toggleMultiplePages ok (2
    columns — the document has one page)`, `aria-pressed` false → **true**, `.pages.multi`
    set; the second click → `toggleMultiplePages ok (1 column)`, `aria-pressed` **false**,
    class gone; the model byte-unchanged throughout (a view toggle).
* Artifact: `tests/parity/l0-wire-results.json` (`via: "wo-l0-gaps L0 wire phase (local
  build)"`, the build sha + wasm/js bytes + the local `base_url`, one entry per act, the
  status-bar item list, the restore proof). The build measured: wasm 7,800,843 B, js
  188,978 B.
* The harness's `census/census/census-l0-acts.json` carries the two rows' POST-WIRE verdicts
  under the same `wo-l0-gaps` via tag (the probe merges them; the pre-wire
  "unreachable-with-reason" evidence stays on each row as `preWireEvidence`). That file
  lives in the harness repo, outside this task's file scope — it is updated in place, not
  committed here (§5).

## 3. Why both rows are gaps (and why they were implemented, not recorded)

* `table.convert-text-to-table`: the probe found no control and no engine string
  (`convertTextToTable` 0 hits in the wasm). The capability existed nowhere — not on the
  ribbon, not on the context menu, not in the engine. A real, user-visible gap: built.
* `statusbar.status-btn-multiple-pages`: the capability (the two-page grid) DID exist on
  the View tab (`#view-multiple-pages`), but the ROW claims the status-bar item and OO
  ships it there (`census-oo.json`, y=872). The L-RESCORE note in the harness ledger
  demoted the row to L0 *because the statusbar item is gone*; the honest closure is to
  ship the item on the existing bus, which is what happened — no new op, no no-op.

## 4. Divergences from the task brief, stated plainly

1. **"quoting" is not an OO option.** The brief says the OO dialog "also offers auto-fit
   and quoting". Auto-fit ships (three radios, see §1.b). OO's `TextToTableDialog` has
   three sections — Table Size, Autofit Behavior, Separate Text at — and no quoting /
   text-qualifier control (that is Excel's text-import dialog). Nothing was invented; the
   module docs say so.
2. **The statusbar row is the "Multiple pages" toggle, not "a button showing the page
   count".** The brief glosses the row as "a statusbar button showing the page count"; the
   measured OO control is `status-btn-multiple-pages`, icon `btn-multiple-pages`, label
   "Multiple pages", `opens: none` — the status-bar twin of the View tab's "Multiple
   Pages". The page count already ships as the status bar's `#status-page` counter
   ("Seite 1 von N"); its OO counterpart is the SEPARATE `label-pages` row (SOURCE-RECONCILE:
   diverged → `sb-page-count`). Built as measured.
3. **The statusbar button dispatches `toggleMultiplePages`, not the View tab's
   `multiplePages`.** Same engine module, same state; only the toggle has an OFF, which a
   pressed-state button needs. The View tab's control is unchanged.
4. **A previous attempt's work was kept, not redone.** The engine module, the ribbon
   module and the spec control were already committed on the archived branch
   (`tf/X-L0-WIRE-rejected-1-…`) but did not compile: the crate-root re-export of
   `text_to_table_shape` was missing, `sig(&ROWS)` compared a `u32` signal through the
   string accessor, the tests opened the DOM shell on host (wasm-bindgen aborts outside
   wasm — the house cfg-twin idiom now guards `dialog::open`), the spec count test was not
   updated and the TS source of truth was not (the `--check` gate was stale), and clippy
   failed on one `field_reassign_with_default`. All fixed here; the statusbar row, the
   knowledge note and the probe are new.

## 5. Follow-ups (out of this task's scope)

* Harness ledger: `census/ledger/build.py`'s `_LR_RESCORE` keeps both rows at L0 with a
  drift-guard that now fires ("the editor grew the control: re-score the row ABOVE L0" /
  "the probe was re-driven on the Leptos editor: re-score"). The next ledger task should
  re-score `table.convert-text-to-table` and `statusbar.status-btn-multiple-pages` from the
  post-wire entries in `census-l0-acts.json` + `tests/parity/l0-wire-results.json`, and
  commit the in-place artifact update in the harness repo.
* The live-control sweep grows 206 → 207 (the Insert tab's `#convert-text-to-table`) and the
  status bar 9 → 10 items — the harness's ribbon census will list them as extras until the
  spec-joined census re-runs (the TS spec already carries the control).
* `ops::multipage`'s OFF path does not restore the zoom the ON path re-fitted (pre-existing;
  the probe recorded zoom 100% → 100% on a one-page 1600 px viewport, so it did not bite
  here). Not this task's.

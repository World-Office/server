# Dialog depth — bring the Leptos editor's dialogs up to ONLYOFFICE depth

Date: 2026-12-09 · Branch: `leptos-port` (base `163f367d4`) · Status: APPROVED 2026-12-09 — campaign `wo-dialog-depth` (task files under `~/.local/share/agentflow/campaigns/wo-dialog-depth/`)

## 1. Problem

The ribbon of the Leptos editor matches ONLYOFFICE (OO) in structure (10/10 tabs, `GAPS 0 of
214 controls`), but not in depth. Behind the buttons the editor answers with thin
single-value panels or — in two places — with nothing. Measured on `163f367d4`:

| Entry | WO today (code) | ONLYOFFICE (documentserver `latest`, source) |
|---|---|---|
| Find / Replace | Find **counts** matches only; Replace **reports an honest error** ("the engine has no text-offset replace op") — `ops/find_replace.rs:1-14` | Find and replace dialog: Search, Replace, Replace all, Case sensitive, Whole words only, Highlight; navigates match to match |
| Paragraph settings | none — `UNAVAILABLE`: "the editor has no paragraph settings dialog" | "Paragraph - advanced settings": Indents & spacing, Line & page breaks, Borders & Fill, Font, Tabs, Paddings |
| Insert link | address only (`ops/links.rs`) | "Link settings": External link / Place in document (Beginning, Headings, Bookmarks), Display, ScreenTip |
| Margins / size | 4 paper sizes + preset margins, one `margin_pt` for all sides (`ops/page_setup.rs`) | "Margins": Top/Bottom/Left/Right, Gutter position, Orientation, Multiple pages, Preview · "Page size": Preset, Width, Height, Custom |
| Lists | list levels promote/demote (`ops/para_text.rs`) | "List settings": Type, Size, Number format, Start at, Alignment, Font, level, indent, Follow number with … |
| Table of contents | heading levels only (`ops/toc.rs`) | "Table of contents": Show page numbers, Right align page numbers, Format as links, Build from styles/outline levels … |
| Columns | acknowledged pending: "columns ok (pending: the engine has no column layout)" (`ops/lang.rs:97`) | "Columns": Number of columns, Width, Spacing, Equal column width, Column divider |

Two more facts shape the design:

* The Leptos ribbon has **no modal dialog at all** (0 `dialog` mentions in `index.html`,
  no `role="dialog"` in `src/`) — every UI is an inline panel.
* The harness's 33 L4 dialog probes measure the **retired** vanilla editor
  (`documenteditor-wysiwyg`, results dated 2026-11-16), so the shipping editor's dialog
  fidelity is unmeasured.

## 2. Goals / non-goals

Goals — each dialog ships as **real depth, gated**:

1. Every field shown does something the engine honours (model → layout → docx).
2. The OO field contract is a **committed golden** with a reproducible extraction path.
3. One shared dialog shell, reused by all dialogs (first modal in this editor).
4. Fields WO cannot honour are **declared** in the contract (`deferred` + reason), never
   shown dead and never silently dropped.

Non-goals: pixel-identical OO dialog chrome; desktop/mobile; Tabs/Font/Paddings tabs;
table/chart/image dialogs; the retired editor's probes.

## 3. OO contract — source and extraction

Authoritative source: the ONLYOFFICE web-apps inside a running documentserver container
(`nc-ooh-onlyoffice-1` on legion — the image `onlyoffice/documentserver`; the WO docserver
image on `:8082` does NOT carry `web-apps/apps`):

```
/var/www/onlyoffice/documentserver/web-apps/apps/documenteditor/main/app/view/{ParagraphSettingsAdvanced,PageMarginsDialog,PageSizeDialog,CustomColumnsDialog,HyperlinkSettingsDialog,TableOfContentsSettings,ListSettingsDialog}.js
/var/www/onlyoffice/documentserver/web-apps/apps/common/main/lib/view/SearchDialog.js
…/documenteditor/main/locale/en.json          (label text, key = <View>.txtXxx)
```

Extraction (measured this session): list `this.(txt|str|text)Xxx` keys per view in order of
appearance, resolve each against `en.json` by view prefix. Entry points are the
`new DE.Views.<Dialog>` call sites (Toolbar / DocumentHolderExt / Links / ParagraphSettings).

Committed golden: `apps/web/apps/ribbon-leptos/gate/dialogs/oo-contract.json` — per dialog:
`title`, `entries` (how a user opens it), `fields` (ordered, with control kind), `deferred`
(fields WO does not ship yet + reason). Regeneration: `gate/dialogs/oo-contract.sh`
(`OO_DS_CONTAINER=<name> docker exec …`); when no container is at hand the golden stands.

### 3.1 Extracted contracts (documentserver `latest`, this session)

* **Find and replace** — Search, Replace, [Replace] [Replace all], Case sensitive, Whole words
  only, Highlight color. Entry: toolbar Find / Replace.
* **Paragraph - advanced settings** — tabs *Indents & spacing* (Alignment: Left/Center/Right/
  Justified · Outline level: Basic text, Level… · Indentation: Left, Right, Special: (none)/
  First line/Hanging, By · Spacing: Before, After, Line spacing: Multiple/At least/Exactly ·
  Don't add interval between paragraphs of the same style), *Line & page breaks* (Page break
  before, Keep lines together, Keep with next, Orphan control, Suppress line numbers, text
  direction Left-to-right / Right-to-left), *Borders & Fill*, *Font*, *Tabs*, *Paddings*.
  Entry: right panel "Show advanced settings" (`view/ParagraphSettings.js:642`), context menu
  Advanced settings (`controller/DocumentHolderExt.js:2133`).
* **Link settings** — External link (Link to) / Place in document (Beginning of document,
  Headings, Bookmarks), Display, ScreenTip text. Entry: Insert ▸ Link, context menu
  Hyperlink / Edit Hyperlink.
* **Margins** — Top, Bottom, Left, Right, Gutter position, Orientation (Portrait/Landscape),
  Multiple pages (Normal, Mirror margins, Inside, Outside), Preview. Entry: Layout ▸ Margins ▾
  last item (`controller/Toolbar.js:2151`). **Page size** — Preset, Width, Height, Custom
  (`Toolbar.js:2113`).
* **List settings** — Type (Symbol / None / New bullet / Number format), Size, Start at,
  Restart list, Alignment (Left/Center/Right), Font (name, Bold, Italic, Color, Like a text),
  Select level, Preview, Include level number, Align at, Text indent, Follow number with
  (Tab character / Space), Add tab stop at. Entry: Home ▸ Bullets/Numbering ▾ ▸ List settings
  (`Toolbar.js:1770`).
* **Table of contents** — Show page numbers, Right align page numbers, leader, Format table
  of contents as links, Build from: Selected styles / Outline levels, levels, style presets;
  Table of figures: Caption label, Include label and number. Entry: References ▸ Table of
  Contents (`controller/Links.js:293/524`).
* **Columns** — Number of columns, Width, Spacing, Equal column width, Column divider.
  Entry: Layout ▸ Columns (`Toolbar.js:2516`), context menu (`DocumentHolderExt.js:1693`).

## 4. Architecture

### 4.1 Dialog shell — `ribbon/dialog.rs` (new, one file + `styles/ops-dialog.css`)

* Leptos component `<Dialog id title tabs on_ok on_cancel>`: overlay + window, `role="dialog"`,
  `aria-modal="true"`, `aria-labelledby`, focus moves to the first field on open, Tab cycles
  inside, Escape = Cancel, Enter = OK, focus returns to the opener.
* State in a `thread_local!` registry, exactly the `PanelState` pattern every `ops/*.rs`
  module already uses; mounted once from `ops::Panels`.
* Look: OO dialog tokens from `ops-theme.css` (same colours, 1px border, OK primary right).
* Units: one unit in v1, **cm** (OO's de default); a `twips↔cm` helper is the only
  conversion code, so inches/mm are a `<select>` away later. Engine values stay twips.

### 4.2 Contract as the gate

* `gate/dialog-contract.cjs <dialog> <url>`: opens the dialog the way a user does (REAL
  clicks on the ribbon / context menu / sidebar), then asserts
  1. **contract** — every OO field is either present in the dialog DOM or listed in
     `deferred`; any third state fails;
  2. **behaviour** — per-dialog probes (below) through the real dialog;
  3. **no page errors**.
* `gate/dialogs.sh <dialog>`: build + serve + run, the house `gate/*.sh` pattern.
* Writes one row per dialog into `tests/parity/dialog-contract-results.json`
  (`fields covered/total`, `deferred`, `behaviour: pass|fail`). The harness ledger re-scores
  the dialog feature rows from this file (task LEDGER) — this replaces the stale
  `ledger/dialog-parity.py` pairing instead of porting 33 probes bound to the retired
  editor's DOM.

### 4.3 Engine work (verified on `163f367d4`)

Already there: model fields `ind_first_line, ind_hanging, spacing_before, spacing_after,
keep_lines, keep_next, page_break_before` (`wo-renderer-wasm/src/props.rs:479-502`); the docx
serializer emits all of them; `apply_para_formatting` accepts 7 keys
(`wo-renderer-wasm/src/lib.rs:3717`); `set_selection_anchor` + `advance_cursor` +
`delete_selection` + `insert_text`; numbering model (`DocxNum`, `DocxAbstractNum`); a `toc`
op family; `get_bookmarks`.

Gaps the tasks close:

| Dialog | Engine gap | Layout gap (`layout.rs` refs today) |
|---|---|---|
| Search | no search op, no replace op | none |
| Paragraph | 7 new format keys: `indentLeft, indentRight, firstLine, hanging, lineSpacingRule, keepNext, keepLines, widowControl`; `w:widowControl` model field | honours `keep_next` 0 · `keep_lines` 0 · `indent_hanging` 0 · `indent_right` 0 |
| Link | `insert-hyperlink` takes one string → JSON `{address\|anchor, display, tooltip}` | none |
| Margins/size | page geometry is `(size name, orientation, one margin)` → per-handle geometry record `{w,h,t,b,l,r}`; legacy args stay as the default | reads the record |
| Lists | per-list numbering definition with overrides (bullet char, font, size, colour, format, start, indent, follow-with) | none |
| TOC | op takes JSON options; page numbers need a second pass (paginate → locate headings → rebuild rows) | none |
| Columns | — | **no multi-column flow exists** — new layout mode |

Persistence gate for every property: `serialize_document` → parse → property present.
ODT is **not** a gate here: the ODT writer (`wo-odf/src/serializer.rs`, `odt_bridge.rs::paragraph_to_odf`)
carries no paragraph properties at all today (font weight/style/colour/text-align only) — a pre-existing
gap of the ODT-standard track. Dialog tasks record that gap; they do not fake it.

### 4.4 Entry points

Mirror OO: context-menu item + sidebar "Show advanced settings" link (Paragraph), last item
of the existing dropdowns (Margins, Size, Lists), the existing button (Link, TOC, Columns).
New ribbon entries go through `packages/editor-common/src/ribbon/specs/word-ribbon.ts` →
`tools/gen-ribbon-spec.mjs` (`--check` stays green); a command that comes alive leaves
`UNAVAILABLE` in the same commit (sweep gate).

## 5. Scope per dialog (MVP / declared deferred)

| # | Dialog | Ships | Declared deferred (in contract + dialog footer note) |
|---|---|---|---|
| D1 | Find and replace | search op (case, whole words), count "n of N", Next/Previous select + scroll, Replace, Replace all (one undo step), highlight matches, wrap-around | regex search, search history |
| D2 | Paragraph | Indents & spacing tab complete; Line & page breaks tab complete (suppress line numbers only if the line-number feature lands first) | Tabs, Font, Paddings, Borders & Fill tabs (already on Home) |
| D3 | Link | External / Place in document (bookmarks, headings), Display, ScreenTip; edit + remove link | frame targets, recent addresses |
| D4 | Margins + Page size | 4 margins, orientation, 4 presets, presets list + custom width/height, per-document | gutter, mirror margins, multi-section "apply to", live preview drawing |
| D5 | List settings | bullet char/font/size/colour; number format/start at/alignment/follow with/text indent | restart list, include level number, multilevel preview |
| D6 | Table of contents | show page numbers (right-align option), format as links, build from outline levels or styles | style gallery presets, table-of-figures extras |
| D7 | Columns | 1–3 columns, equal width, spacing, divider; whole document | unequal widths, per-section columns, newspaper balancing beyond the last page |

## 6. Tasks — campaign `wo-dialog-depth` (sequential, server repo + harness)

Order = user value ÷ risk; every task leaves prod better on its own.

| Task | Scope | Done gate (judged on `^PASS` lines) |
|---|---|---|
| DD-SEARCH | dialog shell + contract golden + contract gate + D1 | `bash gate/dialogs.sh search`; `cargo test -p wo-renderer-wasm` (search/replace unit tests); ribbon lib tests green |
| DD-PARAGRAPH | D2 | `gate/dialogs.sh paragraph`; layout unit tests (indent/hanging/keep/widow move boxes); docx round-trip tests |
| DD-LINK | D3 | `gate/dialogs.sh link`; `gate/links.sh` stays green; docx round trip (`w:tooltip`, `w:anchor`) |
| DD-PAGE | D4 | `gate/dialogs.sh page`; `gate/page-setup.sh` green; docx `w:pgSz`/`w:pgMar` round trip |
| DD-LIST | D5 | `gate/dialogs.sh list`; numbering round-trip tests; `gate/list-render.sh` green |
| DD-TOC | D6 | `gate/dialogs.sh toc`; page-number two-pass test (heading on page 2 → TOC says 2) |
| DD-COLUMNS | D7 | `gate/dialogs.sh columns`; 2-column layout test (paragraphs flow side by side, divider drawn) |
| LEDGER | harness: `ledger/leptos-dialogs.py` re-scores dialog rows from `dialog-contract-results.json`; `build.py` merges; ROADMAP row | `python3 ledger/build.py` clean; `test-no-parked.py` green |

Regression on every task: `bash gate/gaps.sh` → `GAPS 0` (count may grow with new controls),
`node tools/gen-ribbon-spec.mjs --check`, `bash tests/parity/parity-report.sh` → `TOTAL
gaps=0`, `( cd apps/web/apps/ribbon-leptos && cargo test --lib )`, fullframe unchanged
(≥ 97.0 %).

DD-COLUMNS is the only task that adds a layout mode; if it overruns its budget it is split
into its own follow-up campaign without touching the six results before it.

## 7. Verification

* Per task: the gates above, in the task's worktree, output-judged.
* Campaign: all eight rows `behaviour: pass` in `dialog-contract-results.json`; the
  regression list green on merged HEAD; prod deploy through the existing `deploy-legion`
  pipeline (merge → push `leptos-port`), then `build-info.json` sha check and one manual
  open of each dialog on `https://editor.cloud.graphwiz.ai/word/`.
* Honesty rule unchanged: a gate may stay red with a loud reason; a field may not be shown
  if the engine ignores it.

## 8. Risks

| Risk | Mitigation |
|---|---|
| Pagination for keep/widow/TOC page numbers is deeper than it looks | Layout tests are box-level (assert rects), tasks are sequential, each gate is its own |
| Columns is a new layout mode | Last task; split-out path defined above |
| Page-geometry signature churn (every layout call takes the old triple) | Engine-side per-handle record; legacy args remain the default |
| Contract drift when the documentserver image updates | Golden is committed; regeneration script + diff is the update path |
| Dialogs regress the pixel gate | Closed dialogs render nothing; fullframe stays in the regression list |
| Deploy on every push to `leptos-port` | Unchanged flow; additive features, no schema changes |

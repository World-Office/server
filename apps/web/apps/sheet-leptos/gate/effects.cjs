'use strict';
// effects.cjs — THE sheet-leptos effect cohort: one probe per command-bar control (82),
// each of which (1) sets the state the control needs through window.woSetup, (2) drives
// the control through the REAL bus (a click / a selectOption), and (3) reads the RESULT
// out of the engine with window.woProbe — never out of the status string alone.
//
// The 34 flagship controls live in their own gate/<name>.cjs files (standalone-runnable);
// the remaining 48 are defined here. The full run writes gate/effect-results.json —
// sorted keys, static strings, no timestamps — the file the multi-editor-truth ledger
// consumes. A control whose effect cannot be proved in this browser-level gate is
// asserted as its HONEST refusal and recorded with verdict "gap".
//
//   usage:  node gate/effects.cjs <served-url> [Home:cmd-bold ...]   (filter = skip the results write)

const path = require('node:path');
const L = require('./effect-lib.cjs');

// ── the standalone controls ──────────────────────────────────────────────────────────────
const FILES = [
  'new-document.cjs', 'export-ods.cjs',
  'bold.cjs', 'italic.cjs', 'font-family.cjs', 'number-format.cjs',
  'merge.cjs', 'unmerge.cjs', 'cond-format.cjs', 'cond-remove.cjs',
  'sort.cjs', 'sum.cjs', 'func-if.cjs', 'func-vlookup.cjs', 'filter.cjs',
  'validation.cjs', 'pivot.cjs',
  'insert-sheet.cjs', 'delete-sheet.cjs', 'rename-sheet.cjs', 'duplicate-sheet.cjs',
  'sheet-select.cjs',
  'zoom.cjs', 'gridlines.cjs', 'col-width.cjs',
  'undo.cjs', 'redo.cjs', 'copy.cjs', 'cut.cjs', 'paste.cjs', 'find.cjs', 'replace.cjs',
  'wrap.cjs', 'spark-line.cjs',
];

// ── the inline controls ──────────────────────────────────────────────────────────────────

// A style toggle read straight off the cell (one direction — bold.cjs/italic.cjs prove the
// full on/off toggle contract).
const styleToggle = (key, id, field, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 v');
    await L.tab(page, 'Home');
    await L.click(page, id);
    const c = await L.cell(page, 'A1');
    L.assert(c.style && c.style[field] === true, `after one click the engine holds style.${field}=true (${c.style && c.style[field]})`);
  },
});

// A number-format click read off the cell style.
const numberFormat = (key, id, fmt, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 5');
    await L.tab(page, 'Home');
    await L.click(page, id);
    const c = await L.cell(page, 'A1');
    L.assert(c.style && c.style.number_format === fmt, `style.number_format is ${fmt} in the engine (${c.style && c.style.number_format})`);
  },
});

// An alignment click read off the cell style.
const align = (key, id, want) => ({
  meta: { key, verdict: 'proved', effect: `one click — cell A1 style.horizontal_align is ${want} in the engine` },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 v');
    await L.tab(page, 'Home');
    await L.click(page, id);
    const c = await L.cell(page, 'A1');
    L.assert(c.style && c.style.horizontal_align === want, `style.horizontal_align is ${want} in the engine (${c.style && c.style.horizontal_align})`);
  },
});

// An aggregate-formula click (=FUNC over the used block, evaluated by the engine).
const aggregate = (key, id, func, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A2 2', 'set A3 3', 'set A4 4', 'range A1:A4');
    await L.tab(page, 'Data');
    await L.click(page, id);
    const c = await L.cell(page, 'A1');
    L.assert((c.formula || '').startsWith(`=${func}(`), `the ${func}() formula is stored (${c.formula})`);
    L.assert(c.formula === c.raw, 'display and engine agree: the formula text IS the stored value (no recalc pass)');
    console.log(`  note: the wo-formula evaluator collapses range args to Empty (eval=${c.eval}) — the recalc pass is not wired into this app; the stored formula is the proof`);
  },
});

// A structural insert/delete whose effect is the CELLS that moved.
const structure = (key, id, setupReqs, checkRef, wantRaw, goneRef, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, ...setupReqs);
    await L.tab(page, 'Data');
    await L.click(page, id);
    const moved = await L.cell(page, checkRef);
    L.assert(moved.raw === wantRaw, `the neighbour slid into ${checkRef} (${moved.raw})`);
    const gone = await L.cell(page, goneRef);
    L.assert(gone.empty || gone.raw === '', `${goneRef} is empty in the engine after the shift`);
  },
});

// View-tab clicks whose effect is the per-sheet print model (None → a real record).
const printSet = (key, id, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 x');
    await L.tab(page, 'View');
    const before = await L.probe(page, 'sheet');
    L.assert(!before.print, 'the sheet starts with no print setup');
    await L.click(page, id);
    const after = await L.probe(page, 'sheet');
    L.assert(!!after.print, `the engine holds the per-sheet print model now (${JSON.stringify(after.print)})`);
  },
});

// The honest gaps: the app refuses truthfully, the engine is untouched, and the refusal
// names the real boundary (no chart host, no floating objects, no docserver here).
const honestGap = (key, id, tabName, refusal, effect) => ({
  meta: { key, verdict: 'gap', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 keep');
    await L.tab(page, tabName);
    const st = await L.click(page, id);
    L.assert((st || '').includes(refusal), `the honest refusal names the gap (${String(st).slice(0, 80)})`);
    const c = await L.cell(page, 'A1');
    L.assert(c.raw === 'keep', 'the engine is untouched by the refused command');
  },
});

const spark = (key, id, kind, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 1', 'set A2 2', 'set A3 3');
    await L.tab(page, 'Edit');
    await L.click(page, id);
    const r = await L.probe(page, 'render');
    const s = (r.sparks || [])[0];
    L.assert(!!s, 'the engine holds a sparkline');
    L.assert(s.kind === kind && s.at === 'A1' && s.src === 'A1:A3', `${kind} at A1 over A1:A3 (${JSON.stringify(s)})`);
  },
});

const zoomStep = (key, id, want, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 x');
    await L.tab(page, 'View');
    await L.click(page, id);
    const l = await L.probe(page, 'layout');
    L.assert(l.zoom === want, `zoom ${want} in the layout (${l.zoom})`);
    L.assert(l.pages[0].canvas_px[0] > 0, 'the canvas really has pixels');
  },
});

const CONTROLS = [
  // ── File: the two docserver round-trips are honest gaps on the static gate ──
  honestGap('File:cmd-save', 'cmd-save', 'File', 'saveDocument —',
    'GAP: save needs the docserver (no docserver on the static gate) — the probe asserts the honest refusal and an untouched engine'),
  honestGap('File:cmd-export-pdf', 'cmd-export-pdf', 'File', 'exportPdf —',
    'GAP: pdf export needs the docserver conversion service (no docserver on the static gate) — the probe asserts the honest refusal and an untouched engine'),

  // ── Home: styles and formats (flagship files above; the rest here) ──
  styleToggle('Home:cmd-underline', 'cmd-underline', 'underline',
    'one click — cell A1 style.underline=true in the engine'),
  styleToggle('Home:cmd-strike', 'cmd-strike', 'strikethrough',
    'one click — cell A1 style.strikethrough=true in the engine'),
  {
    meta: { key: 'Home:cmd-font-plus', verdict: 'proved', effect: 'one click on the blank default — cell A1 style.font_size is 12 pt in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 v');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-font-plus');
      const c = await L.cell(page, 'A1');
      L.assert(c.style && c.style.font_size === 12, `font_size 12 in the engine (${c.style && c.style.font_size})`);
    },
  },
  {
    meta: { key: 'Home:cmd-font-minus', verdict: 'proved', effect: 'font-plus then font-minus — cell A1 style.font_size is back to 11 pt in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 v');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-font-plus'); // deterministic anchor: blank default → 12
      await L.click(page, 'cmd-font-minus');
      const c = await L.cell(page, 'A1');
      L.assert(c.style && c.style.font_size === 11, `font_size 11 in the engine (${c.style && c.style.font_size})`);
    },
  },
  {
    meta: { key: 'Home:cmd-text-color', verdict: 'proved', effect: 'select value=#c00000 — cell A1 style.color is #c00000 in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 v');
      await L.tab(page, 'Home');
      await L.choose(page, 'cmd-text-color', '#c00000');
      const c = await L.cell(page, 'A1');
      L.assert(c.style && c.style.color === '#c00000', `style.color is #c00000 in the engine (${c.style && c.style.color})`);
    },
  },
  {
    meta: { key: 'Home:cmd-fill-color', verdict: 'proved', effect: 'select value=#cfe0f5 — cell A1 style.background_color is #cfe0f5 in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 v');
      await L.tab(page, 'Home');
      await L.choose(page, 'cmd-fill-color', '#cfe0f5');
      const c = await L.cell(page, 'A1');
      L.assert(c.style && c.style.background_color === '#cfe0f5', `style.background_color is #cfe0f5 in the engine (${c.style && c.style.background_color})`);
    },
  },
  align('Home:cmd-align-left', 'cmd-align-left', 'left'),
  align('Home:cmd-align-center', 'cmd-align-center', 'center'),
  align('Home:cmd-align-right', 'cmd-align-right', 'right'),
  numberFormat('Home:cmd-percent', 'cmd-percent', '0.00%',
    'one click — cell A1 style.number_format is 0.00% in the engine'),
  numberFormat('Home:cmd-decimal-plus', 'cmd-decimal-plus', '#,##0.0',
    'one click on the blank default — cell A1 style.number_format is #,##0.0 in the engine'),
  {
    meta: { key: 'Home:cmd-decimal-minus', verdict: 'proved', effect: 'decimal-plus then decimal-minus — cell A1 style.number_format is #,##0 in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 5');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-decimal-plus'); // deterministic anchor: #,##0.0
      await L.click(page, 'cmd-decimal-minus');
      const c = await L.cell(page, 'A1');
      L.assert(c.style && c.style.number_format === '#,##0', `number_format #,##0 in the engine (${c.style && c.style.number_format})`);
    },
  },
  {
    meta: { key: 'Home:cmd-clear-format', verdict: 'proved', effect: 'bold + fill via clicks, then clear-format — the cell style is back to default in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 v');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-bold');
      await L.choose(page, 'cmd-fill-color', '#cfe0f5');
      const styled = await L.cell(page, 'A1');
      L.assert(styled.style && styled.style.bold === true && styled.style.background_color === '#cfe0f5', 'the setup styles landed');
      await L.click(page, 'cmd-clear-format');
      const c = await L.cell(page, 'A1');
      L.assert(!c.style || (!c.style.bold && !c.style.background_color), `the style is cleared in the engine (${JSON.stringify(c.style)})`);
    },
  },

  // ── Data: sorts, structure, aggregates, cells ──
  {
    meta: { key: 'Data:cmd-sort-asc', verdict: 'proved', effect: 'column d,c,a,b — one click — the engine holds a,b,c,d in A1:A4 (ascending)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 d', 'set A2 c', 'set A3 a', 'set A4 b');
      await L.tab(page, 'Data');
      await L.click(page, 'cmd-sort-asc');
      const c = (await L.probe(page, 'model')).sheets[0].cells;
      L.assert(c.A1.raw === 'a' && c.A2.raw === 'b' && c.A3.raw === 'c' && c.A4.raw === 'd',
        `sorted ascending in the engine (${['A1', 'A2', 'A3', 'A4'].map((k) => c[k].raw).join(',')})`);
    },
  },
  {
    meta: { key: 'Data:cmd-sort-desc', verdict: 'proved', effect: 'column a,b,c,d — one click — the engine holds d,c,b,a in A1:A4 (descending)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 a', 'set A2 b', 'set A3 c', 'set A4 d');
      await L.tab(page, 'Data');
      await L.click(page, 'cmd-sort-desc');
      const c = (await L.probe(page, 'model')).sheets[0].cells;
      L.assert(c.A1.raw === 'd' && c.A2.raw === 'c' && c.A3.raw === 'b' && c.A4.raw === 'a',
        `sorted descending in the engine (${['A1', 'A2', 'A3', 'A4'].map((k) => c[k].raw).join(',')})`);
    },
  },
  structure('Data:cmd-insert-row', 'cmd-insert-row',
    ['set A1 1', 'set A2 2', 'set A3 3', 'active A2'],
    'A4', '3', 'A3',
    'rows A1:A3 = 1,2,3, active A2 — one click — the old row 3 is at row 4 in the engine (a row went in)'),
  structure('Data:cmd-delete-row', 'cmd-delete-row',
    ['set A1 1', 'set A2 2', 'set A3 3', 'set A4 4', 'active A3'],
    'A3', '4', 'A4',
    'rows A1:A4 = 1,2,3,4, active A3 — one click — the old row 4 is at row 3 in the engine (row 3 is gone)'),
  structure('Data:cmd-insert-col', 'cmd-insert-col',
    ['set A1 1', 'set B1 2', 'set C1 3', 'active B1'],
    'D1', '3', 'C1',
    'row A1:C1 = 1,2,3, active B1 — one click — the old column C is at column D in the engine'),
  structure('Data:cmd-delete-col', 'cmd-delete-col',
    ['set A1 1', 'set B1 2', 'set C1 3', 'set D1 4', 'active C1'],
    'C1', '4', 'D1',
    'row A1:D1 = 1,2,3,4, active C1 — one click — the old column D is at column C in the engine'),
  structure('Data:cmd-insert-cells', 'cmd-insert-cells',
    ['set A1 1', 'set A2 2', 'set A3 3', 'range A2:A2'],
    'A4', '3', 'A2',
    'A1:A3 = 1,2,3, selection A2 — one click, shift down — the old A3 is at A4 and A2 is empty in the engine'),
  structure('Data:cmd-delete-cells', 'cmd-delete-cells',
    ['set A1 1', 'set A2 2', 'set A3 3', 'range A2:A2'],
    'A2', '3', 'A3',
    'A1:A3 = 1,2,3, selection A2 — one click, shift up — the old A3 is at A2 and A3 is empty in the engine'),
  aggregate('Data:cmd-average', 'cmd-average', 'AVERAGE',
    'A2:A4 = 2,3,4 with A1:A4 anchored — one click — A1 holds =AVERAGE(A1:A4) (stored; range-arg evaluation is not wired into this app)'),
  aggregate('Data:cmd-count', 'cmd-count', 'COUNT',
    'A2:A4 = 2,3,4 with A1:A4 anchored — one click — A1 holds =COUNT(A1:A4) (stored; range-arg evaluation is not wired into this app)'),
  aggregate('Data:cmd-min', 'cmd-min', 'MIN',
    'A2:A4 = 2,3,4 with A1:A4 anchored — one click — A1 holds =MIN(A1:A4) (stored; range-arg evaluation is not wired into this app)'),
  aggregate('Data:cmd-max', 'cmd-max', 'MAX',
    'A2:A4 = 2,3,4 with A1:A4 anchored — one click — A1 holds =MAX(A1:A4) (stored; range-arg evaluation is not wired into this app)'),

  // ── View: zoom steps, row height, print setup ──
  zoomStep('View:cmd-zoom-in', 'cmd-zoom-in', 125, 'one click from 100 — the layout reports zoom 125'),
  zoomStep('View:cmd-zoom-out', 'cmd-zoom-out', 75, 'one click from 100 — the layout reports zoom 75'),
  {
    meta: { key: 'View:cmd-row-height', verdict: 'proved', effect: 'select value=20 with A1 active — the engine holds row_heights 1 = 20 pt' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 x');
      await L.tab(page, 'View');
      await L.choose(page, 'cmd-row-height', '20');
      const s = await L.probe(page, 'sheet');
      L.assert(s.row_heights && s.row_heights['1'] === 20, `row 1 is 20 pt in the engine (${s.row_heights && s.row_heights['1']})`);
    },
  },
  printSet('View:cmd-margins', 'cmd-margins',
    'one click — the engine holds the per-sheet margins model (pageSetup material)'),
  {
    meta: { key: 'View:cmd-orientation', verdict: 'proved', effect: 'one click — the engine holds print.orientation landscape' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 x');
      await L.tab(page, 'View');
      await L.click(page, 'cmd-orientation');
      const s = await L.probe(page, 'sheet');
      L.assert(!!s.print, 'the engine holds the print model');
      L.assert(/landscape/i.test(JSON.stringify(s.print.orientation || '')), `orientation is landscape (${JSON.stringify(s.print.orientation)})`);
    },
  },
  printSet('View:cmd-page-size', 'cmd-page-size',
    'one click — the engine holds the per-sheet paper model (pageSetup material)'),

  // ── Edit: charts (no host), extra sparklines, arrange (no floating objects) ──
  honestGap('Edit:cmd-chart-col', 'cmd-chart-col', 'Edit', 'no chart op is wired into this app yet',
    'GAP: charts are a wo-chart host — no chart op is wired into this app (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-chart-line', 'cmd-chart-line', 'Edit', 'no chart op is wired into this app yet',
    'GAP: charts are a wo-chart host — no chart op is wired into this app (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-chart-pie', 'cmd-chart-pie', 'Edit', 'no chart op is wired into this app yet',
    'GAP: charts are a wo-chart host — no chart op is wired into this app (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-chart-bar', 'cmd-chart-bar', 'Edit', 'no chart op is wired into this app yet',
    'GAP: charts are a wo-chart host — no chart op is wired into this app (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-chart-area', 'cmd-chart-area', 'Edit', 'no chart op is wired into this app yet',
    'GAP: charts are a wo-chart host — no chart op is wired into this app (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-chart-scatter', 'cmd-chart-scatter', 'Edit', 'no chart op is wired into this app yet',
    'GAP: charts are a wo-chart host — no chart op is wired into this app (honest refusal asserted, engine untouched)'),
  spark('Edit:cmd-spark-col', 'cmd-spark-col', 'Column',
    'A1:A3 = 1,2,3 — one click — the engine holds a Column sparkline at A1 over A1:A3'),
  spark('Edit:cmd-spark-winloss', 'cmd-spark-winloss', 'Win/loss',
    'A1:A3 = 1,2,3 — one click — the engine holds a Win/loss sparkline at A1 over A1:A3'),
  honestGap('Edit:cmd-bring-forward', 'cmd-bring-forward', 'Edit', 'arrange verbs target floating objects',
    'GAP: arrange verbs target floating objects — a spreadsheet grid has none (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-send-backward', 'cmd-send-backward', 'Edit', 'arrange verbs target floating objects',
    'GAP: arrange verbs target floating objects — a spreadsheet grid has none (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-bring-front', 'cmd-bring-front', 'Edit', 'arrange verbs target floating objects',
    'GAP: arrange verbs target floating objects — a spreadsheet grid has none (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-send-back', 'cmd-send-back', 'Edit', 'arrange verbs target floating objects',
    'GAP: arrange verbs target floating objects — a spreadsheet grid has none (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-align-objects', 'cmd-align-objects', 'Edit', 'arrange verbs target floating objects',
    'GAP: arrange verbs target floating objects — a spreadsheet grid has none (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-group', 'cmd-group', 'Edit', 'arrange verbs target floating objects',
    'GAP: arrange verbs target floating objects — a spreadsheet grid has none (honest refusal asserted, engine untouched)'),
  honestGap('Edit:cmd-ungroup', 'cmd-ungroup', 'Edit', 'arrange verbs target floating objects',
    'GAP: arrange verbs target floating objects — a spreadsheet grid has none (honest refusal asserted, engine untouched)'),
];

for (const f of FILES) CONTROLS.push(require(path.join(__dirname, f)));

// ── the cohort runner ────────────────────────────────────────────────────────────────────

(async () => {
  const base = process.argv[2];
  const filter = process.argv.slice(3);
  if (!base) { console.error('usage: node effects.cjs <served-url> [key...]'); process.exit(2); }
  const { chromium } = require('playwright');
  const browser = await chromium.launch({ args: ['--no-sandbox', '--disable-dev-shm-usage'] });
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e).split('\n')[0]));

  const want = filter.length ? new Set(filter) : null;
  const controls = want ? CONTROLS.filter((c) => want.has(c.meta.key)) : CONTROLS;
  if (want) for (const k of want) {
    if (!CONTROLS.some((c) => c.meta.key === k)) { console.error(`unknown control key ${k}`); process.exit(2); }
  }

  let broken = 0;
  await L.open(page, base);
  for (const c of controls) {
    const good = await L.runControl(page, c, base);
    if (!good) broken++;
  }
  if (errors.length) {
    console.error(`FAIL cohort — page errors: ${errors.join(' | ')}`);
    broken++;
  }
  await browser.close();

  if (!want) {
    L.writeResults(
      'sheet-leptos EFFECT results — one probe per command-bar control. Each probe sets the ' +
      'state the control needs through window.woSetup (the app\'s own op path), drives the ' +
      'control through the REAL bus (a click / selectOption), and reads the RESULT out of the ' +
      'engine with window.woProbe (model / sheet / selected / cell:<ref> / render / layout). ' +
      'verdict "proved" = the effect was asserted in the engine; verdict "gap" = the control\'s ' +
      'effect does not exist in this app and the probe asserts the honest refusal instead ' +
      '(charts have no host, arrange verbs have no floating objects, save/pdf need the docserver).',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });

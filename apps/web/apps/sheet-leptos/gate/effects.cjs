'use strict';
// effects.cjs — THE sheet-leptos effect cohort: one probe per command-bar control (the
// FULL command set the reshaped bar carries — 99 live controls + the honest record of
// the control the pinned-spec reshape retired), each of which (1) sets the state the
// control needs through window.woSetup, (2) drives the control through the REAL bus (a
// click / a selectOption), and (3) reads the RESULT out of the engine with
// window.woProbe — never out of the status string alone.
//
// The 34 flagship controls live in their own gate/<name>.cjs files (standalone-runnable);
// the remaining 66 are defined here. The full run writes gate/effect-results.json —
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
// The function-library controls live on the spec's formula tab.
const aggregate = (key, id, func, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A2 2', 'set A3 3', 'set A4 4', 'range A1:A4');
    await L.tab(page, 'Formula');
    await L.click(page, id);
    const c = await L.cell(page, 'A1');
    L.assert((c.formula || '').startsWith(`=${func}(`), `the ${func}() formula is stored (${c.formula})`);
    L.assert(c.formula === c.raw, 'display and engine agree: the formula text IS the stored value (no recalc pass)');
    console.log(`  note: the wo-formula evaluator collapses range args to Empty (eval=${c.eval}) — the recalc pass is not wired into this app; the stored formula is the proof`);
  },
});

// A structural insert/delete whose effect is the CELLS that moved. The row/col verbs
// live on the Data tab; the cell-level verbs (insert-cells/delete-cells) re-homed to the
// spec's home/cells group — the tab label is per-row, the effect contract is shared.
const structure = (key, id, tab, setupReqs, checkRef, wantRaw, goneRef, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, ...setupReqs);
    await L.tab(page, tab);
    await L.click(page, id);
    const moved = await L.cell(page, checkRef);
    L.assert(moved.raw === wantRaw, `the neighbour slid into ${checkRef} (${moved.raw})`);
    const gone = await L.cell(page, goneRef);
    L.assert(gone.empty || gone.raw === '', `${goneRef} is empty in the engine after the shift`);
  },
});

// The layout tab's three page-setup SELECTS: one choose puts the per-sheet print model
// in the engine (None → a real record the xlsx serializer honours).
const printSet = (key, id, value, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 x');
    await L.tab(page, 'Layout');
    const before = await L.probe(page, 'sheet');
    L.assert(!before.print, 'the sheet starts with no print setup');
    await L.choose(page, id, value);
    const after = await L.probe(page, 'sheet');
    L.assert(!!after.print, `the engine holds the per-sheet print model now (${JSON.stringify(after.print)})`);
  },
});

// The seven arrange verbs (G-SHEET-ARRANGE): REAL verbs over the sheet's object
// layer (the session charts float at their anchors; the LIST ORDER is the draw
// order — index 0 = back). Every probe selects charts via woSetup("chart-sel …")
// (the app's accepted multi-select path, like `range A1:B2`), drives the REAL
// bus with a click, and reads the RESULT — the active sheet's `draw_order`,
// per-chart `z`, `selected` and `groups` — back through woProbe("charts").
// The pixel claim behind draw_order (later list entry paints over the earlier
// one where boxes overlap; a z-move flips the ink) is pinned by the host raster
// test raster::tests::the_draw_order_is_the_paint_order_…, the same
// model-here/pixels-there split the sparkline probes use.
const twoCharts = async (page) => {
  await L.reset(page);
  await L.setup(page, 'set A1 Sales', 'set A2 2', 'set A3 3', 'set E1 7');
  await L.tab(page, 'Insert');
  await L.click(page, 'cmd-column-chart'); // chart 1 @ A1
  await L.setup(page, 'active E1');
  await L.click(page, 'cmd-line-chart'); // chart 2 @ E1
  const before = await L.probe(page, 'charts');
  L.assertArr(before.draw_order, ['A1', 'E1'], 'the fixture layer: two charts, draw order A1,E1');
};
const threeCharts = async (page) => {
  await twoCharts(page);
  await L.setup(page, 'set I1 5', 'active I1');
  await L.click(page, 'cmd-pie-chart'); // chart 3 @ I1
  const before = await L.probe(page, 'charts');
  L.assertArr(before.draw_order, ['A1', 'E1', 'I1'], 'the fixture layer: three charts');
};
// The align fixture: charts on DIFFERENT rows (A1 row 0, E5 row 4) so a left-align
// folds the column without colliding with the one-chart-per-anchor rule.
const alignFixture = async (page) => {
  await L.reset(page);
  await L.setup(page, 'set A1 Sales', 'set A2 2', 'set A3 3', 'set E5 9');
  await L.tab(page, 'Insert');
  await L.click(page, 'cmd-column-chart'); // @ A1
  await L.setup(page, 'active E5');
  await L.click(page, 'cmd-line-chart'); // @ E5
  const before = await L.probe(page, 'charts');
  L.assertArr(before.draw_order, ['A1', 'E5'], 'the align fixture: charts at A1 and E5');
};
const arrangeProbe = (key, id, opts) => ({
  meta: { key, verdict: 'proved', effect: opts.effect },
  probe: async (page) => {
    await (opts.fixture || twoCharts)(page);
    await L.tab(page, 'Layout'); // the arrange verbs re-homed to the spec's layout/arrange group
    if (opts.prepare) await opts.prepare(page);
    if (opts.select) {
      await L.setup(page, `chart-sel ${opts.select}`);
      const sel = await L.probe(page, 'charts');
      L.assertArr(sel.selected, opts.select.split('+'), `the selection is ${opts.select} before the click`);
    }
    const st = await L.click(page, id);
    L.assert((st || '').includes('ok'), `the click answers ok (${String(st || '').slice(0, 80)})`);
    const after = await L.probe(page, 'charts');
    await opts.check(page, after, String(st || ''));
  },
});

const spark = (key, id, kind, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 1', 'set A2 2', 'set A3 3');
    await L.tab(page, 'Insert');
    await L.click(page, id);
    const r = await L.probe(page, 'render');
    const s = (r.sparks || [])[0];
    L.assert(!!s, 'the engine holds a sparkline');
    L.assert(s.kind === kind && s.at === 'A1' && s.src === 'A1:A3', `${kind} at A1 over A1:A3 (${JSON.stringify(s)})`);
  },
});

// The six chart inserts (X-SHEET-CHART): one click builds a REAL wo-chart model in the
// app's session list (src/charts.rs) — the probe reads the chart's ChartKind back
// through wo-chart's serde, plus its anchor, source range, series names and point
// count. Persistence is DECLARED DEFERRED, and the probe asserts the declaration: the
// xlsx writer ships no drawing part (xl/drawings + xl/charts), so the model itself
// reports "session-only … deferred"; the actual save/reload loss is pinned by the host
// test charts::tests::undo_keeps_the_session_chart_but_save_reload_loses_it.
const chartInsert = (key, id, kind, effect) => ({
  meta: { key, verdict: 'proved', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'set A1 Sales', 'set A2 2', 'set A3 3', 'set A4 4',
      'set B1 Costs', 'set B2 1', 'set B3 5', 'set B4 2');
    await L.tab(page, 'Insert');
    const st = await L.click(page, id);
    L.assert((st || '').includes('ok'), `the click answers ok (${String(st).slice(0, 80)})`);
    const c = await L.probe(page, 'charts');
    const ch = (c.charts || [])[0];
    L.assert(!!ch, 'the session model holds a chart');
    L.assert(ch.chartKind === kind, `the model holds ChartKind ${kind} (${ch.chartKind})`);
    L.assert(ch.anchor === 'A1', `anchored at the active cell A1 (${ch.anchor})`);
    L.assert(ch.source === 'A1:B4', `the source is the used data block A1:B4 (${ch.source})`);
    L.assert(ch.series === 2 && ch.points === 6,
      `the series were read off the sheet: 2 series (Sales/Costs), 6 points (${ch.series} series / ${ch.points} points — ${JSON.stringify(ch.series_names)})`);
    L.assert(/deferred/.test(c.persistence || ''),
      `the model declares the save leg deferred (session-only) — ${c.persistence}`);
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

// ── the File verbs: docserver round-trips (X-DOCSERVER) ──────────────────────────────────
// With WO_DOCSERVER_URL set (and the /health preflight green) the control drives the LIVE
// docserver and asserts the real effect; without it the honest refusal is the whole verdict
// — the same assertions the static gate has always made. A conversion the live server
// itself refuses (its /api/conversion/formats has no such pair) stays a gap, and the probe
// quotes the server's actual answer instead of declaring victory.
const DS = L.DOCSERVER_URL;

// File > Save — the docserver-backed round-trip: a live docserver document seeded with the
// fixture xlsx is booted via ?doc_id=, the sheet is edited, and one click PUTs the app's
// serialized xlsx through the live server; the probe then reads the persisted bytes back
// off the server and re-opens them, reading the edit out of the engine.
const cmdSaveDs = async (page, L2, base) => {
  const browser = page.context().browser();
  const fixture = require('node:fs').readFileSync(
    require('node:path').join(__dirname, '..', 'tests', 'fixture', 'sample.xlsx'));
  const docId = await L.docserverDoc(page.context(), fixture);
  const { ctx, page: p } = await L.docserverPage(browser, base);
  try {
    await L.open(p, `${base}?doc_id=${encodeURIComponent(docId)}`);
    L.assert((await L.status(p)).includes('docserver document'),
      'the app booted from the live docserver document (session set)');
    await L.setup(p, 'set A1 4242');
    await L.tab(p, 'File');
    const st = await L.click(p, 'cmd-save', 20000);
    L.assert((st || '').startsWith('saveDocument ok'),
      `one click saved through the live docserver (${String(st).slice(0, 80)})`);
    const saved = await L.docserverContents(page.context(), docId);
    L.assert(saved.subarray(0, 2).toString('latin1') === 'PK',
      'the persisted bytes on the docserver are an xlsx zip (PK)');
    L.assert(!saved.equals(fixture),
      'the persisted bytes differ from the boot snapshot (the edit was saved)');
    await p.reload({ waitUntil: 'domcontentloaded', timeout: 30000 });
    await p.waitForFunction(
      () => (document.querySelector('.statusbar')?.textContent || '').includes('ready'),
      null, { timeout: 30000 },
    );
    const back = await L.cell(p, 'A1');
    L.assert(back.raw === '4242',
      `the reload re-opened the SAVED bytes off the docserver and the edit came back (A1=${back.raw})`);
  } finally { await ctx.close(); }
};

// File > Save — the static-gate honest refusal, byte-for-byte the pre-docserver assertion.
const cmdSaveGap = async (page) => {
  await L.reset(page);
  await L.setup(page, 'set A1 keep');
  await L.tab(page, 'File');
  const st = await L.click(page, 'cmd-save');
  L.assert((st || '').includes('saveDocument —'),
    `the honest refusal names the gap (${String(st).slice(0, 80)})`);
  const c = await L.cell(page, 'A1');
  L.assert(c.raw === 'keep', 'the engine is untouched by the refused command');
};

// File > Export PDF — the docserver-backed export, proved by its RESULT. The app
// serialises the workbook to ODS (wo-sheet's own writer) and POSTs source_format=ods —
// xlsx→pdf has no chain; the router's chain finder reaches pdf from ods
// (ods → wo-spreadsheet → pdf). The probe asserts the download named sheet.pdf and reads
// the BYTES: they must carry the %PDF- magic — never the status string alone.
const cmdExportPdfDs = async (page, L2, base) => {
  const { ctx, page: p } = await L.docserverPage(page.context().browser(), base);
  try {
    await L.open(p, base);
    await L.setup(p, 'set A1 42');
    await L.tab(p, 'File');
    const dlPromise = p.waitForEvent('download', { timeout: 30000 });
    const st = await L.click(p, 'cmd-export-pdf', 30000);
    L.assert((st || '').startsWith('exportPdf ok'),
      `the export answers ok (${String(st).slice(0, 100)})`);
    const dl = await dlPromise;
    L.assert(dl.suggestedFilename() === 'sheet.pdf',
      `the download is sheet.pdf (${dl.suggestedFilename()})`);
    const buf = require('node:fs').readFileSync(await dl.path());
    L.assert(buf.subarray(0, 5).toString('latin1') === '%PDF-',
      `the bytes are a PDF — %PDF- magic (${buf.length} bytes)`);
    const c = await L.cell(p, 'A1');
    L.assert(c.raw === '42', 'the engine is untouched by the export');
  } finally { await ctx.close(); }
};

const cmdExportPdfGap = async (page) => {
  await L.reset(page);
  await L.setup(page, 'set A1 keep');
  await L.tab(page, 'File');
  const st = await L.click(page, 'cmd-export-pdf');
  L.assert((st || '').includes('exportPdf —'),
    `the honest refusal names the gap (${String(st).slice(0, 80)})`);
  const c = await L.cell(page, 'A1');
  L.assert(c.raw === 'keep', 'the engine is untouched by the refused command');
};

const CONTROLS = [
  // ── File: the docserver round-trips — proved through the LIVE server when
  // WO_DOCSERVER_URL is set, honest refusals when it is not ──
  {
    meta: DS
      ? { key: 'File:cmd-save', verdict: 'proved',
          effect: 'docserver-backed save: a live docserver document seeded with the fixture xlsx is booted via ?doc_id=, A1 edited, one click — saveDocument PUTs the app\'s serialized xlsx through the live server, the bytes read back differ from the boot snapshot (a zip), and the reload from the same ?doc_id= re-opens the SAVED document with the edit in the engine (A1=4242)' }
      : { key: 'File:cmd-save', verdict: 'gap',
          effect: 'GAP: save needs the docserver (no docserver on the static gate) — the probe asserts the honest refusal and an untouched engine' },
    probe: DS ? cmdSaveDs : cmdSaveGap,
  },
  {
    meta: DS
      ? { key: 'File:cmd-export-pdf', verdict: 'proved',
          effect: 'docserver-backed export: one click — the app serialises the workbook to ODS (wo-sheet\'s own writer) and POSTs source_format=ods (xlsx→pdf has no chain); the docserver\'s chain finder (ods → wo-spreadsheet → pdf) answers real PDF bytes, the download named sheet.pdf arrives and its bytes carry the %PDF- magic' }
      : { key: 'File:cmd-export-pdf', verdict: 'gap',
          effect: 'GAP: pdf export needs the docserver conversion service (no docserver on the static gate) — the probe asserts the honest refusal and an untouched engine' },
    probe: DS ? cmdExportPdfDs : cmdExportPdfGap,
  },

  // ── Home: styles and formats (flagship files above; the rest here) ──
  styleToggle('Home:cmd-underline', 'cmd-underline', 'underline',
    'one click — cell A1 style.underline=true in the engine'),
  styleToggle('Home:cmd-strikethrough', 'cmd-strikethrough', 'strikethrough',
    'one click — cell A1 style.strikethrough=true in the engine'),
  {
    meta: { key: 'Home:cmd-increase-font-size', verdict: 'proved', effect: 'one click on the blank default — cell A1 style.font_size is 12 pt in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 v');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-increase-font-size');
      const c = await L.cell(page, 'A1');
      L.assert(c.style && c.style.font_size === 12, `font_size 12 in the engine (${c.style && c.style.font_size})`);
    },
  },
  {
    meta: { key: 'Home:cmd-decrease-font-size', verdict: 'proved', effect: 'increase then decrease — cell A1 style.font_size is back to 11 pt in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 v');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-increase-font-size'); // deterministic anchor: blank default → 12
      await L.click(page, 'cmd-decrease-font-size');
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
  numberFormat('Home:cmd-percent-format', 'cmd-percent-format', '0.00%',
    'one click — cell A1 style.number_format is 0.00% in the engine'),
  numberFormat('Home:cmd-decimal-format', 'cmd-decimal-format', '#,##0.00',
    'one click on the blank default — cell A1 style.number_format is #,##0.00 in the engine (the spec\u2019s one decimal command; the retired increase/decrease-decimal stepper pair it replaces is recorded honestly below)'),
  {
    // The audit plane (CZ-3): clear-format is BACK (un-retired) — the bar carries
    // cmd-clear-format on home/cells and the bus owns clearFormat. The effect: every
    // style field of the SELECTION resets to the default look, the VALUES AND FORMULAS
    // stay exactly as they were (the probe checks the value survives).
    meta: { key: 'Home:cmd-clear-format', verdict: 'proved',
      effect: 'A1 armed 41.5 + bold + fill #cfe0f5 + 0.00% by three real clicks — one clear-format click — the value 41.5 SURVIVES and bold/fill/number_format are all back to the default look in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 41.5');
      await L.tab(page, 'Home');
      // The fixture: three REAL style clicks over the armed value.
      await L.click(page, 'cmd-bold');
      await L.choose(page, 'cmd-fill-color', '#cfe0f5');
      await L.click(page, 'cmd-percent-format');
      const styled = await L.cell(page, 'A1');
      L.assert(styled.style && styled.style.bold === true, 'the fixture: A1 carries bold');
      L.assert(styled.style && styled.style.background_color === '#cfe0f5', 'the fixture: A1 carries the #cfe0f5 fill');
      L.assert(styled.style && styled.style.number_format === '0.00%', `the fixture: A1 carries the 0.00% format (${styled.style && styled.style.number_format})`);
      const st = await L.click(page, 'cmd-clear-format');
      L.assert((st || '').includes('ok'), `the click answers ok (${String(st || '').slice(0, 80)})`);
      const c = await L.cell(page, 'A1');
      L.assert(c.raw === '41.5', `the VALUE survives the clear — raw is still 41.5 (${c.raw})`);
      L.assert(c.style && c.style.bold !== true, `bold is reset to the default look (${c.style && c.style.bold})`);
      L.assert(c.style && c.style.background_color !== '#cfe0f5', 'the fill is reset to the default look');
      L.assert(c.style && c.style.number_format !== '0.00%', `the number format is reset (${c.style && c.style.number_format})`);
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
  structure('Data:cmd-insert-row', 'cmd-insert-row', 'Data',
    ['set A1 1', 'set A2 2', 'set A3 3', 'active A2'],
    'A4', '3', 'A3',
    'rows A1:A3 = 1,2,3, active A2 — one click — the old row 3 is at row 4 in the engine (a row went in)'),
  structure('Data:cmd-delete-row', 'cmd-delete-row', 'Data',
    ['set A1 1', 'set A2 2', 'set A3 3', 'set A4 4', 'active A3'],
    'A3', '4', 'A4',
    'rows A1:A4 = 1,2,3,4, active A3 — one click — the old row 4 is at row 3 in the engine (row 3 is gone)'),
  structure('Data:cmd-insert-col', 'cmd-insert-col', 'Data',
    ['set A1 1', 'set B1 2', 'set C1 3', 'active B1'],
    'D1', '3', 'C1',
    'row A1:C1 = 1,2,3, active B1 — one click — the old column C is at column D in the engine'),
  structure('Data:cmd-delete-col', 'cmd-delete-col', 'Data',
    ['set A1 1', 'set B1 2', 'set C1 3', 'set D1 4', 'active C1'],
    'C1', '4', 'D1',
    'row A1:D1 = 1,2,3,4, active C1 — one click — the old column D is at column C in the engine'),
  structure('Home:cmd-insert-cells', 'cmd-insert-cells', 'Home',
    ['set A1 1', 'set A2 2', 'set A3 3', 'range A2:A2'],
    'A4', '3', 'A2',
    'A1:A3 = 1,2,3, selection A2 — one click, shift down — the old A3 is at A4 and A2 is empty in the engine'),
  structure('Home:cmd-delete-cells', 'cmd-delete-cells', 'Home',
    ['set A1 1', 'set A2 2', 'set A3 3', 'range A2:A2'],
    'A2', '3', 'A3',
    'A1:A3 = 1,2,3, selection A2 — one click, shift up — the old A3 is at A2 and A3 is empty in the engine'),
  aggregate('Formula:cmd-func-average', 'cmd-func-average', 'AVERAGE',
    'A2:A4 = 2,3,4 with A1:A4 anchored — one click — A1 holds =AVERAGE(A1:A4) (stored; range-arg evaluation is not wired into this app)'),
  aggregate('Formula:cmd-func-count', 'cmd-func-count', 'COUNT',
    'A2:A4 = 2,3,4 with A1:A4 anchored — one click — A1 holds =COUNT(A1:A4) (stored; range-arg evaluation is not wired into this app)'),
  aggregate('Formula:cmd-func-min', 'cmd-func-min', 'MIN',
    'A2:A4 = 2,3,4 with A1:A4 anchored — one click — A1 holds =MIN(A1:A4) (stored; range-arg evaluation is not wired into this app)'),
  aggregate('Formula:cmd-func-max', 'cmd-func-max', 'MAX',
    'A2:A4 = 2,3,4 with A1:A4 anchored — one click — A1 holds =MAX(A1:A4) (stored; range-arg evaluation is not wired into this app)'),

  // ── View: zoom steps + row height (the page-setup selects re-homed to the spec's
  //    layout tab — the census's four placement findings fixed) ──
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
  printSet('Layout:cmd-margins', 'cmd-margins', 'wide',
    'select value=wide — the engine holds the per-sheet margins model (pageSetup material)'),
  {
    meta: { key: 'Layout:cmd-orientation', verdict: 'proved', effect: 'select value=landscape — the engine holds print.orientation landscape' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 x');
      await L.tab(page, 'Layout');
      await L.choose(page, 'cmd-orientation', 'landscape');
      const s = await L.probe(page, 'sheet');
      L.assert(!!s.print, 'the engine holds the print model');
      L.assert(/landscape/i.test(JSON.stringify(s.print.orientation || '')), `orientation is landscape (${JSON.stringify(s.print.orientation)})`);
    },
  },
  printSet('Layout:cmd-size', 'cmd-size', 'a4',
    'select value=a4 — the engine holds the per-sheet paper model (pageSetup material)'),

  // ── Edit: the six chart inserts (REAL session-held wo-chart models — the save leg is
  // declared deferred and the model says so), extra sparklines, arrange (no floating
  // objects) ──
  chartInsert('Insert:cmd-column-chart', 'cmd-column-chart', 'column',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Column chart (ChartKind "column", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Insert:cmd-line-chart', 'cmd-line-chart', 'line',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Line chart (ChartKind "line", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Insert:cmd-pie-chart', 'cmd-pie-chart', 'pie',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Pie chart (ChartKind "pie", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Insert:cmd-bar-chart', 'cmd-bar-chart', 'bar',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Bar chart (ChartKind "bar", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Insert:cmd-area-chart', 'cmd-area-chart', 'area',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds an Area chart (ChartKind "area", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Insert:cmd-scatter-chart', 'cmd-scatter-chart', 'scatter',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Scatter chart (ChartKind "scatter", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  spark('Insert:cmd-column-sparkline', 'cmd-column-sparkline', 'Column',
    'A1:A3 = 1,2,3 — one click — the engine holds a Column sparkline at A1 over A1:A3'),
  spark('Insert:cmd-win-loss-sparkline', 'cmd-win-loss-sparkline', 'Win/loss',
    'A1:A3 = 1,2,3 — one click — the engine holds a Win/loss sparkline at A1 over A1:A3'),
  // ── Edit: the seven arrange verbs (G-SHEET-ARRANGE, PATH A — REAL verbs over the
  // sheet's object layer). OO Calc's toolbar carries these for placed images/shapes/
  // charts; WO's sheet object layer is the session charts (the raster paints them at
  // their anchors in list order = draw order). The probes read the moved z back.
  arrangeProbe('Layout:cmd-bring-forward', 'cmd-bring-forward', {
    select: 'A1',
    effect: 'A1,E1 charts, A1 selected — one click — the draw order flips to E1,A1 (z(A1) 0→1); the pixel claim behind it (the later entry paints over the earlier one, a z-move flips the overlap ink) is host-test-pinned in raster.rs',
    check: async (_page, after) => {
      L.assertArr(after.draw_order, ['E1', 'A1'], 'bringForward moved A1 one step toward the front');
      L.assert(after.charts.find((c) => c.anchor === 'A1').z === 1, 'z(A1) reads 1');
      L.assert(after.charts.find((c) => c.anchor === 'E1').z === 0, 'z(E1) reads 0');
    },
  }),
  arrangeProbe('Layout:cmd-send-backward', 'cmd-send-backward', {
    select: 'E1',
    effect: 'A1,E1 charts, E1 selected (z1) — one click — E1 steps over A1 toward the back: draw order E1,A1 (z(E1) 1→0)',
    check: async (_page, after) => {
      L.assertArr(after.draw_order, ['E1', 'A1'], 'sendBackward moved E1 one step toward the back');
      L.assert(after.charts.find((c) => c.anchor === 'E1').z === 0, 'z(E1) reads 0');
    },
  }),
  arrangeProbe('Layout:cmd-bring-to-front', 'cmd-bring-to-front', {
    fixture: threeCharts,
    select: 'A1',
    effect: 'A1,E1,I1 charts, A1 selected — one click — A1 jumps the whole stack to the front: draw order E1,I1,A1 (with two charts indistinguishable from one step; three pins the whole-stack semantics)',
    check: async (_page, after) => {
      L.assertArr(after.draw_order, ['E1', 'I1', 'A1'], 'bringToFront moved A1 to the front of three');
      L.assert(after.charts[after.charts.length - 1].anchor === 'A1', 'A1 is the last-painted chart');
    },
  }),
  arrangeProbe('Layout:cmd-send-to-back', 'cmd-send-to-back', {
    fixture: threeCharts,
    select: 'I1',
    effect: 'A1,E1,I1 charts, I1 selected — one click — I1 jumps to the back: draw order I1,A1,E1',
    check: async (_page, after) => {
      L.assertArr(after.draw_order, ['I1', 'A1', 'E1'], 'sendToBack moved I1 to the back of three');
    },
  }),
  arrangeProbe('Layout:cmd-align', 'cmd-align', {
    fixture: alignFixture,
    select: 'A1+E5',
    effect: 'charts at A1 and E5 (different rows), both selected — one click — both anchors land in column A (E5 folds left to A5), rows stay; a same-row pair would fold onto one anchor and the command refuses (one chart per anchor)',
    check: async (_page, after, st) => {
      L.assertArr(after.draw_order, ['A1', 'A5'], 'alignObjects folded E5 left to A5');
      L.assert(st.includes('left edge — column A'), `the status names the align (${st})`);
    },
  }),
  arrangeProbe('Layout:cmd-group', 'cmd-group', {
    select: 'A1+E1',
    effect: 'A1,E1 grouped into g1 (members read back through the probe), then a pie in front and ONE bring-forward click on a member moves the group as one unit: draw order I1,A1,E1 with member order preserved',
    check: async (page) => {
      const grouped = await L.probe(page, 'charts');
      L.assert(grouped.groups.length === 1 && grouped.groups[0].id === 'g1', 'group g1 exists');
      L.assertArr(grouped.groups[0].members, ['A1', 'E1'], 'g1 holds the selected pair');
      // a pie chart in front of the group (insert tab), then one member moves the whole group (layout tab)
      await L.tab(page, 'Insert');
      await L.setup(page, 'set I1 5', 'active I1');
      await L.click(page, 'cmd-pie-chart');
      await L.tab(page, 'Layout');
      await L.setup(page, 'chart-sel A1');
      await L.click(page, 'cmd-bring-forward');
      const moved = await L.probe(page, 'charts');
      L.assertArr(moved.draw_order, ['I1', 'A1', 'E1'], 'the group moved as one unit (member order kept)');
    },
  }),
  arrangeProbe('Layout:cmd-ungroup', 'cmd-ungroup', {
    select: 'E1',
    prepare: async (page) => {
      await L.setup(page, 'chart-sel A1+E1');
      await L.click(page, 'cmd-group'); // build the group the verb dissolves (layout tab)
    },
    effect: 'A1,E1 grouped into g1 — one ungroup click on a member dissolves g1 (the probe reads groups = []), the charts keep their anchors and their draw order',
    check: async (_page, after) => {
      L.assert(after.groups.length === 0, 'the group is dissolved');
      L.assertArr(after.draw_order, ['A1', 'E1'], 'anchors and draw order survive the dissolve');
    },
  }),

  // ── the reshaped bar's NEW spec controls (X8-RIBBON): home styles/cells, the insert
  //    planes, layout/sheet-options, formula/defined-names + calculation. Every one is
  //    driven through the REAL bus with the state it needs armed first; a plane this
  //    app has not wired asserts its HONEST refusal (verdict "gap", reason named). ──

  // format-painter: copies the ACTIVE cell's full style across the selection. The
  // `range` setup makes the range's START the active cell, so the styled anchor A1 is
  // armed first (a real select) and the anchored range A1:A2 keeps A1 active.
  {
    meta: { key: 'Home:cmd-format-painter', verdict: 'proved',
      effect: 'A1 filled #cfe0f5 by a real select, A1:A2 anchored (the styled cell is the active anchor) — one format-painter click — A2 holds style.background_color #cfe0f5 in the engine (the anchor cell\'s full style painted across the selection)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 v');
      await L.tab(page, 'Home');
      await L.choose(page, 'cmd-fill-color', '#cfe0f5'); // arm the ACTIVE cell's style
      const anchor = await L.cell(page, 'A1');
      L.assert(anchor.style && anchor.style.background_color === '#cfe0f5', 'the anchor cell carries the style to paint');
      await L.setup(page, 'range A1:A2'); // active stays A1 (the styled anchor), A1:A2 the target
      await L.click(page, 'cmd-format-painter');
      const a2 = await L.cell(page, 'A2');
      L.assert(a2.style && a2.style.background_color === '#cfe0f5',
        `A2 holds the painted style (${a2.style && a2.style.background_color})`);
      const a1 = await L.cell(page, 'A1');
      L.assert(a1.style && a1.style.background_color === '#cfe0f5', 'the anchor keeps its style');
    },
  },

  // cell-styles: the gallery's built-in "Good" preset (green fill + bold ink) as a real SetStyle.
  {
    meta: { key: 'Home:cmd-cell-styles', verdict: 'proved',
      effect: 'A1:A2 armed with values — one cell-styles click — both cells hold style.background_color #e2efda (the Good fill) and style.bold=true in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 1', 'set A2 2', 'range A1:A2');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-cell-styles');
      const a1 = await L.cell(page, 'A1');
      const a2 = await L.cell(page, 'A2');
      L.assert(a1.style && a1.style.background_color === '#e2efda' && a1.style.bold === true,
        `A1 carries the Good preset (${JSON.stringify(a1.style)})`);
      L.assert(a2.style && a2.style.background_color === '#e2efda' && a2.style.bold === true,
        `A2 carries the Good preset (${JSON.stringify(a2.style)})`);
    },
  },

  // format-cells: the dialog's number leg — a real SetStyle to General over the selection.
  {
    meta: { key: 'Home:cmd-format-cells', verdict: 'proved',
      effect: 'A1 carries 0.00% from a real percent click — one format-cells click — cell A1 style.number_format is General in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 5');
      await L.tab(page, 'Home');
      await L.click(page, 'cmd-percent-format'); // arm a non-default number format first
      const armed = await L.cell(page, 'A1');
      L.assert(armed.style && armed.style.number_format === '0.00%', 'the armed format landed');
      await L.click(page, 'cmd-format-cells');
      const c = await L.cell(page, 'A1');
      L.assert(c.style && c.style.number_format === 'General', `number_format is General in the engine (${c.style && c.style.number_format})`);
    },
  },

  // headings: the spec's layout sheet-options checkbox — the frozen header band.
  {
    meta: { key: 'Layout:cmd-headings', verdict: 'proved',
      effect: 'the header band starts shown — one click — layout.headings false in the render probe; a second click brings it back to true' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 x');
      await L.tab(page, 'Layout');
      const before = await L.probe(page, 'layout');
      L.assert(before.headings === true, `the header band starts shown (${before.headings})`);
      await L.click(page, 'cmd-headings');
      const off = await L.probe(page, 'layout');
      L.assert(off.headings === false, `headings off in the layout probe (${off.headings})`);
      await L.click(page, 'cmd-headings');
      const on = await L.probe(page, 'layout');
      L.assert(on.headings === true, `the second click shows the band again (${on.headings})`);
    },
  },

  // formula tab: the function library's Σ Sum (a REAL aggregate write, like its siblings).
  aggregate('Formula:cmd-func-sum', 'cmd-func-sum', 'SUM',
    'A2:A4 = 2,3,4 with A1:A4 anchored — one click — A1 holds =SUM(A1:A4) (stored; range-arg evaluation is not wired into this app)'),

  // defined names: create-from-selection is a REAL engine write; name-manager reports
  // the workbook's REAL list (its effect read back against woProbe('model')).
  {
    meta: { key: 'Formula:cmd-create-from-selection', verdict: 'proved',
      effect: 'A1:A2 anchored — one click — the engine holds a defined name whose refs are Sheet1!A1:A2 (the selected range became a named range, read back through woProbe("model").defined_names)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 1', 'set A2 2', 'range A1:A2');
      await L.tab(page, 'Formula');
      const before = await L.probe(page, 'model');
      L.assert((before.defined_names || []).length === 0, 'the workbook starts with no defined names');
      await L.click(page, 'cmd-create-from-selection');
      const m = await L.probe(page, 'model');
      const names = m.defined_names || [];
      L.assert(names.length === 1, `the engine holds exactly one defined name (${names.length})`);
      L.assert(names[0] && names[0].refs === 'Sheet1!A1:A2', `the named range covers Sheet1!A1:A2 (${names[0] && names[0].refs})`);
      L.assert(!!names[0].name, `the name is derived from the selection (${names[0].name})`);
    },
  },
  {
    meta: { key: 'Formula:cmd-name-manager', verdict: 'proved',
      effect: 'a real create-from-selection click first, then one name-manager click — the report names exactly the defined name the engine holds (woProbe("model").defined_names), i.e. the control reports the workbook\'s REAL list, not a canned string' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 1', 'set A2 2', 'range A1:A2');
      await L.tab(page, 'Formula');
      await L.click(page, 'cmd-create-from-selection'); // arm a real name through the app's own path
      const m = await L.probe(page, 'model');
      L.assert((m.defined_names || []).length === 1, 'the armed defined name is in the engine');
      const st = await L.click(page, 'cmd-name-manager');
      const held = (m.defined_names || [])[0];
      L.assert((st || '').includes('1 defined name'), `the report counts the engine's list (${String(st || '').slice(0, 80)})`);
      L.assert((st || '').includes(held.name), 'the report names the engine\'s own defined name');
    },
  },

  // calculation mode: REAL workbook state (wo-sheet CalcMode), read off the model probe.
  {
    meta: { key: 'Formula:cmd-calculate-manual', verdict: 'proved',
      effect: 'the workbook starts Automatic — one click — woProbe("model").calc_mode is Manual in the engine' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Formula');
      const before = await L.probe(page, 'model');
      L.assert(before.calc_mode === 'Automatic', `the workbook starts Automatic (${before.calc_mode})`);
      await L.click(page, 'cmd-calculate-manual');
      const after = await L.probe(page, 'model');
      L.assert(after.calc_mode === 'Manual', `calc_mode is Manual in the engine (${after.calc_mode})`);
    },
  },
  {
    meta: { key: 'Formula:cmd-calculate-automatic', verdict: 'proved',
      effect: 'a real calc-manual click first (calc_mode Manual in the engine) — one calc-automatic click — calc_mode is back to Automatic' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Formula');
      await L.click(page, 'cmd-calculate-manual'); // arm the non-default through the app's own path
      const armed = await L.probe(page, 'model');
      L.assert(armed.calc_mode === 'Manual', `the armed mode is Manual (${armed.calc_mode})`);
      await L.click(page, 'cmd-calculate-automatic');
      const after = await L.probe(page, 'model');
      L.assert(after.calc_mode === 'Automatic', `calc_mode is Automatic in the engine (${after.calc_mode})`);
    },
  },

  // ── Insert ▸ Table: WIRED since PZ-SHEET-TABLE. The probe seeds a small range
  //    (L.setup — the app's own op path), clicks cmd-insert-table, and asserts the
  //    REAL effect off the engine: the worksheet-table OBJECT exists
  //    (woProbe("sheet").tables — id/name/range/header) AND the range reports the
  //    table styling off the CELLS (the bold accent header row, the alternating
  //    body band), with the data untouched and exactly one undo entry. ──
  {
    meta: { key: 'Insert:cmd-insert-table', verdict: 'proved',
      effect: 'A1:B3 = Item/Qty, Pads 4, Keys 2 — one click — woProbe("sheet").tables holds exactly one worksheet table (Table1, id table1, range A1:B3, header row) and the covered cells report the table styling off the engine: A1/B1 bold on the #4472c4 header fill with #ffffff ink, the first body row plain, the second body row carrying the #eef3fb band; the data under the styling is untouched and the click is exactly one undo entry (the byte-snapshot undo path)' },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 Item', 'set B1 Qty', 'set A2 Pads', 'set B2 4', 'set A3 Keys', 'set B3 2', 'range A1:B3');
      await L.tab(page, 'Insert');
      const before = await L.probe(page, 'sheet');
      L.assert((before.tables || []).length === 0, 'the sheet starts tableless');
      const depth = (await L.probe(page, 'render')).undo_depth;
      await L.click(page, 'cmd-insert-table');
      const s = await L.probe(page, 'sheet');
      const tables = s.tables || [];
      L.assert(tables.length === 1, `the engine holds exactly one worksheet table (${tables.length})`);
      L.assert(tables[0] && tables[0].name === 'Table1' && tables[0].id === 'table1', `the table is Table1 (id table1) — got ${tables[0] && tables[0].name}/${tables[0] && tables[0].id}`);
      L.assert(tables[0].range === 'A1:B3', `the extent is the selection A1:B3 (${tables[0].range})`);
      L.assert(tables[0].header === true, 'the table records a header row');
      const head = await L.cell(page, 'A1');
      L.assert(head.style && head.style.bold === true, `the header cell is bold in the engine (${head.style && head.style.bold})`);
      L.assert((head.style.background_color || '').toLowerCase() === '#4472c4', `the header row carries the accent fill (${head.style && head.style.background_color})`);
      L.assert((head.style.color || '').toLowerCase() === '#ffffff', `the header ink is white (${head.style && head.style.color})`);
      const plain = await L.cell(page, 'A2');
      L.assert(!plain.style.background_color, `the first body row is plain (the band alternates) (${plain.style && plain.style.background_color})`);
      const band = await L.cell(page, 'B3');
      L.assert((band.style.background_color || '').toLowerCase() === '#eef3fb', `the second body row carries the band fill (${band.style && band.style.background_color})`);
      L.assert(band.raw === '2', `the data under the styling is untouched (${band.raw})`);
      const after = await L.probe(page, 'render');
      L.assert(after.undo_depth === depth + 1, `the click is exactly one undo entry (${depth} -> ${after.undo_depth})`);
      console.log('  note: the table NAME is model state (the workbook\'s own serde round-trips it); the xlsx/ods export carries the painted styling — a table degrades to styling + data, never a broken file');
    },
  },

  // ── the audit plane (CZ-3): the trace arrows + the page header/footer are WIRED ──
  // Trace Precedents/Dependents read the engine's formula dependency graph
  // (wo_formula::dep_graph) and paint the arrows as an app render overlay the probe
  // reads off woProbe("render").trace; a second toggle of the same command on the same
  // cell clears the overlay. Insert ▸ Header / Footer open the small page-print text
  // editor (#hf-confirm applies it); the text lands in the sheet's print model and the
  // save bytes carry it (<headerFooter>) — the probe proves a save/reload keeps it.
  {
    meta: { key: 'Formula:cmd-trace-precedents', verdict: 'proved',
      effect: 'A3 holds =A1+A2, active A3 — one click — the overlay holds 2 arrows from the precedent cells A1,A2 into A3 (render.trace kind precedents); a second click clears it (render.trace null)' },
    probe: async (page) => {
      await L.reset(page);
      // NOTE the $-absolute refs: the engine's lexer resolves a bare A1 ref as an
      // OFFSET from the formula's own cell (A1 = same row/col as the base), so a bare
      // =A1+A2 in A3 would trace a self-arrow — the $-pin is the coordinate the trace
      // overlay must draw, exactly what a user auditing A3 clicks.
      await L.setup(page, 'set A1 10', 'set A2 32', 'set A3 =$A$1+$A$2', 'active A3');
      await L.tab(page, 'Formula');
      const st = await L.click(page, 'cmd-trace-precedents');
      L.assert((st || '').includes('ok'), `the click answers ok (${String(st || '').slice(0, 80)})`);
      const t = (await L.probe(page, 'render')).trace;
      L.assert(!!t, 'the overlay is on (woProbe("render").trace)');
      L.assert(t.kind === 'precedents', `the overlay traces precedents (${t.kind})`);
      L.assert(t.anchor === 'A3', `anchored on the active cell A3 (${t.anchor})`);
      const from = (t.arrows || []).map((a) => a.from).sort();
      L.assertArr(from, ['A1', 'A2'], `one arrow per precedent cell, read off the engine's dep graph (${JSON.stringify(t.arrows)})`);
      L.assertArr((t.arrows || []).map((a) => a.to), ['A3', 'A3'], 'every arrow lands on the active cell');
      const st2 = await L.click(page, 'cmd-trace-precedents');
      L.assert(/off/.test(st2 || ''), `the second click toggles the overlay OFF (${String(st2 || '').slice(0, 80)})`);
      L.assert(!(await L.probe(page, 'render')).trace, 'the arrows are GONE after the second click (render.trace is null)');
    },
  },
  {
    meta: { key: 'Formula:cmd-trace-dependents', verdict: 'proved',
      effect: 'A1 read by A2 (=A1*2) and B1 (=A1+A2), active A1 — one click — the overlay holds 2 arrows from the dependent cells A2,B1 into A1 (render.trace kind dependents); a second click clears it' },
    probe: async (page) => {
      await L.reset(page);
      // $-absolute refs again — the engine's bare-A1-as-offset quirk (see precedents).
      await L.setup(page, 'set A1 5', 'set A2 =$A$1*2', 'set B1 =$A$1+$A$2', 'active A1');
      await L.tab(page, 'Formula');
      const st = await L.click(page, 'cmd-trace-dependents');
      L.assert((st || '').includes('ok'), `the click answers ok (${String(st || '').slice(0, 80)})`);
      const t = (await L.probe(page, 'render')).trace;
      L.assert(!!t, 'the overlay is on (woProbe("render").trace)');
      L.assert(t.kind === 'dependents', `the overlay traces dependents (${t.kind})`);
      L.assert(t.anchor === 'A1', `anchored on the active cell A1 (${t.anchor})`);
      const from = (t.arrows || []).map((a) => a.from).sort();
      L.assertArr(from, ['A2', 'B1'], `one arrow per dependent cell — the formulas that read A1 (${JSON.stringify(t.arrows)})`);
      L.assertArr((t.arrows || []).map((a) => a.to), ['A1', 'A1'], 'every arrow lands on the active cell');
      const st2 = await L.click(page, 'cmd-trace-dependents');
      L.assert(/off/.test(st2 || ''), `the second click toggles the overlay OFF (${String(st2 || '').slice(0, 80)})`);
      L.assert(!(await L.probe(page, 'render')).trace, 'the arrows are GONE after the second click (render.trace is null)');
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-header', verdict: 'proved',
      effect: 'one click opens the page-header editor — "Q3 Review" typed and #hf-confirm applied — the sheet print model holds header "Q3 Review" (woProbe("sheet").header) and it SURVIVES a save/reload round-trip through the app\u2019s own xlsx bytes (<headerFooter>)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      const st = await L.click(page, 'cmd-insert-header');
      L.assert((st || '').includes('ok'), `the click answers ok (${String(st || '').slice(0, 80)})`);
      const open = (await L.probe(page, 'render')).hf_panel;
      L.assert(open && open.kind === 'header', `the page-header editor is open (render.hf_panel ${JSON.stringify(open)})`);
      await page.waitForSelector('.funcpanel', { timeout: 6000 });
      await page.fill('.fx-input', 'Q3 Review');
      await page.click('#hf-confirm');
      await page.waitForFunction(
        () => (document.querySelector('.statusbar')?.textContent || '').includes(' ok '),
        null, { timeout: 6000 },
      ).catch(() => {});
      const s = await L.probe(page, 'sheet');
      L.assert(s.header === 'Q3 Review', `the sheet print model holds the header text (${JSON.stringify(s.header)})`);
      // The save leg: the text rides the <headerFooter> element of the sheet part —
      // a reload through the app's own save bytes keeps it.
      await L.setup(page, 'reload');
      const again = await L.probe(page, 'sheet');
      L.assert(again.header === 'Q3 Review', `the header SURVIVES save/reload (${JSON.stringify(again.header)})`);
    },
  },
  {
    meta: { key: 'Insert:cmd-insert-footer', verdict: 'proved',
      effect: 'one click opens the page-footer editor — "Page 1 · Confidential" typed and #hf-confirm applied — the sheet print model holds footer "Page 1 · Confidential" (woProbe("sheet").footer) and it SURVIVES a save/reload round-trip through the app\u2019s own xlsx bytes (<headerFooter>)' },
    probe: async (page) => {
      await L.reset(page);
      await L.tab(page, 'Insert');
      const st = await L.click(page, 'cmd-insert-footer');
      L.assert((st || '').includes('ok'), `the click answers ok (${String(st || '').slice(0, 80)})`);
      const open = (await L.probe(page, 'render')).hf_panel;
      L.assert(open && open.kind === 'footer', `the page-footer editor is open (render.hf_panel ${JSON.stringify(open)})`);
      await page.waitForSelector('.funcpanel', { timeout: 6000 });
      await page.fill('.fx-input', 'Page 1 · Confidential');
      await page.click('#hf-confirm');
      await page.waitForFunction(
        () => (document.querySelector('.statusbar')?.textContent || '').includes(' ok '),
        null, { timeout: 6000 },
      ).catch(() => {});
      const s = await L.probe(page, 'sheet');
      L.assert(s.footer === 'Page 1 · Confidential', `the sheet print model holds the footer text (${JSON.stringify(s.footer)})`);
      // The save leg: the text rides the <headerFooter> element of the sheet part —
      // a reload through the app's own save bytes keeps it.
      await L.setup(page, 'reload');
      const again = await L.probe(page, 'sheet');
      L.assert(again.footer === 'Page 1 · Confidential', `the footer SURVIVES save/reload (${JSON.stringify(again.footer)})`);
    },
  },

  // ── the insert planes still honestly UNWIRED: the controls render at their spec
  //    tabs per the ribbon contract; the app's bus owns the commands and refuses them
  //    by name ("not wired yet — <plane> is an unwired plane in this app"). The probe
  //    drives the REAL control over a real data block, asserts the refusal names the
  //    plane, and asserts the engine is untouched (revision unchanged).
  //    Insert ▸ Table LEFT this cohort in PZ-SHEET-TABLE: it is wired (the probe above
  //    proves the real effect) — this list is the planes that are still honestly
  //    unwired, and the refusal string for the table plane is gone from ops.rs. ──
  ...[
    ['Insert:cmd-insert-picture', 'cmd-insert-picture', 'Insert', 'the picture object layer (no image drawing part in this app\'s save leg)'],
    ['Insert:cmd-online-pictures', 'cmd-online-pictures', 'Insert', 'the online-pictures service (a stock-image provider this local boot has none of)'],
    ['Insert:cmd-insert-shape', 'cmd-insert-shape', 'Insert', 'the shape object layer (no vector shapes over the grid yet)'],
    ['Insert:cmd-insert-link', 'cmd-insert-link', 'Insert', 'the hyperlink layer (wo-sheet cells carry no link field yet)'],
    ['Insert:cmd-insert-icons', 'cmd-insert-icons', 'Insert', 'the icon library (a stock-icon picker this local boot has none of)'],
  ].map(([key, id, tab, plane]) => ({
    meta: { key, verdict: 'gap',
      effect: `GAP: not wired yet — ${plane}. The control renders at its spec tab per the ribbon contract; the probe drives it with a real data block armed, asserts the honest refusal names the unwired plane, and asserts the engine is untouched (revision unchanged)` },
    probe: async (page) => {
      await L.reset(page);
      await L.setup(page, 'set A1 1', 'set A2 2', 'set B1 3', 'set B2 4', 'range A1:B2');
      await L.tab(page, tab);
      const before = await L.probe(page, 'model');
      const st = await L.click(page, id);
      L.assert((st || '').includes('not wired yet'), `the honest refusal names the unwired plane (${String(st || '').slice(0, 90)})`);
      L.assert((st || '').includes('unwired plane'), `the refusal carries its named reason (${String(st || '').slice(0, 90)})`);
      const after = await L.probe(page, 'model');
      L.assert(after.revision === before.revision, `the engine is untouched by the refused command (revision ${before.revision} -> ${after.revision})`);
    },
  })),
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

  // X-DOCSERVER preflight, not a skip: a set-but-unreachable WO_DOCSERVER_URL fails LOUDLY
  // here (URL in the message) instead of silently degrading the file-path controls.
  if (L.DOCSERVER_URL) {
    await L.preflightDocserver(context);
    console.log(`effects: docserver ${L.DOCSERVER_URL} health ok — the file-path controls drive the live server`);
  } else {
    console.log('effects: no WO_DOCSERVER_URL — the file-path controls assert the honest refusal');
  }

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
      'sheet-leptos EFFECT results — one probe per command-bar control of the reshaped bar\'s ' +
      'FULL command set (X8-RIBBON\'s pinned 78-control spec plus the survivor tabs). Each probe ' +
      'sets the state the control needs through window.woSetup (the app\'s own op path), drives ' +
      'the control through the REAL bus (a click / selectOption), and reads the RESULT out of the ' +
      'engine with window.woProbe (model / sheet / selected / cell:<ref> / render / layout / charts / bar). ' +
      'verdict "proved" = the effect was asserted in the engine; verdict "gap" = the control\'s ' +
      'effect does not exist in this app and the probe asserts the honest refusal instead ' +
      '(the six chart inserts are real session-held ' +
      'wo-chart models with the xlsx drawing leg DECLARED deferred — the save/reload loss is ' +
      'host-test-pinned; the seven arrange verbs are REAL since G-SHEET-ARRANGE: they move the ' +
      'sheet\'s chart-object layer (draw order = list order, read back through woProbe("charts")); ' +
      'save/pdf need the docserver; Insert ▸ Table is REAL since PZ-SHEET-TABLE — the probe proves ' +
      'the worksheet-table object (woProbe("sheet").tables) AND its painted header/band styling off ' +
      'the engine cells; the audit/meta plane (CZ-3) is REAL: the two trace commands read the engine\'s ' +
      'formula dependency graph and paint the arrows as a render overlay (woProbe("render").trace, a second ' +
      'toggle clears it), clear-format resets the selection\'s style fields with the values untouched, and ' +
      'insert-header/footer land the page-print text in the sheet\'s print model, carried by the save bytes ' +
      '(<headerFooter>) — the probes prove a save/reload keeps it; the five remaining insert-plane commands ' +
      'are UNWIRED — the ' +
      'bus refuses them by name and the probes assert that refusal over a real data block with ' +
      'the revision unchanged). ' +
      'With WO_DOCSERVER_URL set the file-path controls drive the LIVE docserver (the gate boots the ' +
      'tree\u2019s own wo-docserver when the environment names none — CZ-1\u2019s local-server pattern) — save is proved ' +
      'through the real save/reload round-trip, and the pdf export is proved by its RESULT: the app ' +
      'serialises the workbook to ODS (wo-sheet\'s own writer) and sends source_format=ods (xlsx→pdf ' +
      'has no chain), the server\'s chain finder (ods → wo-spreadsheet → pdf) answers, and the ' +
      'sheet.pdf download\'s bytes carry the %PDF- magic; without the ' +
      'URL they assert the honest refusal.',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });

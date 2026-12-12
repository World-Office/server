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
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-chart-col'); // chart 1 @ A1
  await L.setup(page, 'active E1');
  await L.click(page, 'cmd-chart-line'); // chart 2 @ E1
  const before = await L.probe(page, 'charts');
  L.assertArr(before.draw_order, ['A1', 'E1'], 'the fixture layer: two charts, draw order A1,E1');
};
const threeCharts = async (page) => {
  await twoCharts(page);
  await L.setup(page, 'set I1 5', 'active I1');
  await L.click(page, 'cmd-chart-pie'); // chart 3 @ I1
  const before = await L.probe(page, 'charts');
  L.assertArr(before.draw_order, ['A1', 'E1', 'I1'], 'the fixture layer: three charts');
};
// The align fixture: charts on DIFFERENT rows (A1 row 0, E5 row 4) so a left-align
// folds the column without colliding with the one-chart-per-anchor rule.
const alignFixture = async (page) => {
  await L.reset(page);
  await L.setup(page, 'set A1 Sales', 'set A2 2', 'set A3 3', 'set E5 9');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-chart-col'); // @ A1
  await L.setup(page, 'active E5');
  await L.click(page, 'cmd-chart-line'); // @ E5
  const before = await L.probe(page, 'charts');
  L.assertArr(before.draw_order, ['A1', 'E5'], 'the align fixture: charts at A1 and E5');
};
const arrangeProbe = (key, id, opts) => ({
  meta: { key, verdict: 'proved', effect: opts.effect },
  probe: async (page) => {
    await (opts.fixture || twoCharts)(page);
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
    await L.tab(page, 'Edit');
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
    await L.tab(page, 'Edit');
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

  // ── Edit: the six chart inserts (REAL session-held wo-chart models — the save leg is
  // declared deferred and the model says so), extra sparklines, arrange (no floating
  // objects) ──
  chartInsert('Edit:cmd-chart-col', 'cmd-chart-col', 'column',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Column chart (ChartKind "column", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Edit:cmd-chart-line', 'cmd-chart-line', 'line',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Line chart (ChartKind "line", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Edit:cmd-chart-pie', 'cmd-chart-pie', 'pie',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Pie chart (ChartKind "pie", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Edit:cmd-chart-bar', 'cmd-chart-bar', 'bar',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Bar chart (ChartKind "bar", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Edit:cmd-chart-area', 'cmd-chart-area', 'area',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds an Area chart (ChartKind "area", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  chartInsert('Edit:cmd-chart-scatter', 'cmd-chart-scatter', 'scatter',
    'A1:B4 = Sales 2,3,4 / Costs 1,5,2 — one click — the session model holds a Scatter chart (ChartKind "scatter", wo-chart serde) anchored at A1 over A1:B4: 2 series, 6 points; session-only, the xlsx drawing leg is declared deferred (the save/reload loss is host-test-pinned)'),
  spark('Edit:cmd-spark-col', 'cmd-spark-col', 'Column',
    'A1:A3 = 1,2,3 — one click — the engine holds a Column sparkline at A1 over A1:A3'),
  spark('Edit:cmd-spark-winloss', 'cmd-spark-winloss', 'Win/loss',
    'A1:A3 = 1,2,3 — one click — the engine holds a Win/loss sparkline at A1 over A1:A3'),
  // ── Edit: the seven arrange verbs (G-SHEET-ARRANGE, PATH A — REAL verbs over the
  // sheet's object layer). OO Calc's toolbar carries these for placed images/shapes/
  // charts; WO's sheet object layer is the session charts (the raster paints them at
  // their anchors in list order = draw order). The probes read the moved z back.
  arrangeProbe('Edit:cmd-bring-forward', 'cmd-bring-forward', {
    select: 'A1',
    effect: 'A1,E1 charts, A1 selected — one click — the draw order flips to E1,A1 (z(A1) 0→1); the pixel claim behind it (the later entry paints over the earlier one, a z-move flips the overlap ink) is host-test-pinned in raster.rs',
    check: async (_page, after) => {
      L.assertArr(after.draw_order, ['E1', 'A1'], 'bringForward moved A1 one step toward the front');
      L.assert(after.charts.find((c) => c.anchor === 'A1').z === 1, 'z(A1) reads 1');
      L.assert(after.charts.find((c) => c.anchor === 'E1').z === 0, 'z(E1) reads 0');
    },
  }),
  arrangeProbe('Edit:cmd-send-backward', 'cmd-send-backward', {
    select: 'E1',
    effect: 'A1,E1 charts, E1 selected (z1) — one click — E1 steps over A1 toward the back: draw order E1,A1 (z(E1) 1→0)',
    check: async (_page, after) => {
      L.assertArr(after.draw_order, ['E1', 'A1'], 'sendBackward moved E1 one step toward the back');
      L.assert(after.charts.find((c) => c.anchor === 'E1').z === 0, 'z(E1) reads 0');
    },
  }),
  arrangeProbe('Edit:cmd-bring-front', 'cmd-bring-front', {
    fixture: threeCharts,
    select: 'A1',
    effect: 'A1,E1,I1 charts, A1 selected — one click — A1 jumps the whole stack to the front: draw order E1,I1,A1 (with two charts indistinguishable from one step; three pins the whole-stack semantics)',
    check: async (_page, after) => {
      L.assertArr(after.draw_order, ['E1', 'I1', 'A1'], 'bringToFront moved A1 to the front of three');
      L.assert(after.charts[after.charts.length - 1].anchor === 'A1', 'A1 is the last-painted chart');
    },
  }),
  arrangeProbe('Edit:cmd-send-back', 'cmd-send-back', {
    fixture: threeCharts,
    select: 'I1',
    effect: 'A1,E1,I1 charts, I1 selected — one click — I1 jumps to the back: draw order I1,A1,E1',
    check: async (_page, after) => {
      L.assertArr(after.draw_order, ['I1', 'A1', 'E1'], 'sendToBack moved I1 to the back of three');
    },
  }),
  arrangeProbe('Edit:cmd-align-objects', 'cmd-align-objects', {
    fixture: alignFixture,
    select: 'A1+E5',
    effect: 'charts at A1 and E5 (different rows), both selected — one click — both anchors land in column A (E5 folds left to A5), rows stay; a same-row pair would fold onto one anchor and the command refuses (one chart per anchor)',
    check: async (_page, after, st) => {
      L.assertArr(after.draw_order, ['A1', 'A5'], 'alignObjects folded E5 left to A5');
      L.assert(st.includes('left edge — column A'), `the status names the align (${st})`);
    },
  }),
  arrangeProbe('Edit:cmd-group', 'cmd-group', {
    select: 'A1+E1',
    effect: 'A1,E1 grouped into g1 (members read back through the probe), then a pie in front and ONE bring-forward click on a member moves the group as one unit: draw order I1,A1,E1 with member order preserved',
    check: async (page) => {
      const grouped = await L.probe(page, 'charts');
      L.assert(grouped.groups.length === 1 && grouped.groups[0].id === 'g1', 'group g1 exists');
      L.assertArr(grouped.groups[0].members, ['A1', 'E1'], 'g1 holds the selected pair');
      // a pie chart in front of the group, then one member moves the whole group
      await L.setup(page, 'set I1 5', 'active I1');
      await L.click(page, 'cmd-chart-pie');
      await L.setup(page, 'chart-sel A1');
      await L.click(page, 'cmd-bring-forward');
      const moved = await L.probe(page, 'charts');
      L.assertArr(moved.draw_order, ['I1', 'A1', 'E1'], 'the group moved as one unit (member order kept)');
    },
  }),
  arrangeProbe('Edit:cmd-ungroup', 'cmd-ungroup', {
    select: 'E1',
    prepare: async (page) => {
      await L.setup(page, 'chart-sel A1+E1');
      await L.click(page, 'cmd-group'); // build the group the verb dissolves
    },
    effect: 'A1,E1 grouped into g1 — one ungroup click on a member dissolves g1 (the probe reads groups = []), the charts keep their anchors and their draw order',
    check: async (_page, after) => {
      L.assert(after.groups.length === 0, 'the group is dissolved');
      L.assertArr(after.draw_order, ['A1', 'E1'], 'anchors and draw order survive the dissolve');
    },
  }),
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
      'sheet-leptos EFFECT results — one probe per command-bar control. Each probe sets the ' +
      'state the control needs through window.woSetup (the app\'s own op path), drives the ' +
      'control through the REAL bus (a click / selectOption), and reads the RESULT out of the ' +
      'engine with window.woProbe (model / sheet / selected / cell:<ref> / render / layout / charts). ' +
      'verdict "proved" = the effect was asserted in the engine; verdict "gap" = the control\'s ' +
      'effect does not exist in this app and the probe asserts the honest refusal instead ' +
      '(the six chart inserts are real session-held ' +
      'wo-chart models with the xlsx drawing leg DECLARED deferred — the save/reload loss is ' +
      'host-test-pinned; the seven arrange verbs are REAL since G-SHEET-ARRANGE: they move the ' +
      'sheet\'s chart-object layer (draw order = list order, read back through woProbe("charts")); ' +
      'save/pdf need the docserver). ' +
      'With WO_DOCSERVER_URL set the file-path controls drive the LIVE docserver — save is proved ' +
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

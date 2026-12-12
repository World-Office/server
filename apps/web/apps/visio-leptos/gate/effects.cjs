'use strict';
// effects.cjs — THE visio-leptos effect cohort: one probe per command-bar control
// (30), each of which (1) sets the state the control needs through window.woSetup, (2)
// drives the control through the REAL bus (a click / a selectOption), and (3) reads the
// RESULT out of the engine with window.woProbe — never out of the status string alone.
//
// The 24 fluid controls live in their own gate/<name>.cjs files (standalone-runnable);
// the remaining 6 are defined here: the four docserver-dependent file verbs (proved
// through the LIVE server when WO_DOCSERVER_URL answers, honest refusals when it does
// not) and the two Edit hosts E-FORMAT-HONESTY turned from declared gaps into proved
// controls (find, formatDocument). The full run writes
// gate/effect-results.json — sorted keys, static strings, no timestamps — the file the
// multi-editor-truth ledger consumes.
//
//   usage:  node gate/effects.cjs <served-url> [Home:cmd-add-slide ...]  (filter = skip the results write)

const path = require('node:path');
const L = require('./effect-lib.cjs');

// ── the standalone controls ──────────────────────────────────────────────────────────────
const FILES = [
  'new-document.cjs',
  'insert-rectangle.cjs', 'insert-process.cjs', 'insert-decision.cjs', 'insert-ellipse.cjs',
  'duplicate-shape.cjs', 'move-shape.cjs', 'delete-shape.cjs', 'connect-shapes.cjs',
  'select-all.cjs', 'clear-selection.cjs', 'undo.cjs', 'redo.cjs',
  'zoom.cjs', 'zoom-in.cjs', 'zoom-out.cjs', 'fit-page.cjs', 'fit-width.cjs',
  'minimap.cjs', 'snap.cjs', 'theme.cjs',
  'cut.cjs', 'copy.cjs', 'paste.cjs', 'replace.cjs',
];

// ── the inline controls ──────────────────────────────────────────────────────────────────

// The File verbs: docserver round-trips (X-DOCSERVER).
// ── the File verbs: docserver round-trips (X-DOCSERVER) ──────────────────────────────────
// With WO_DOCSERVER_URL set (and the /health preflight green) the control drives the LIVE
// docserver and asserts the real effect; without it the honest refusal is the whole verdict
// — the same assertions the static gate has always made. The docserver-backed controls run
// on their own bridged fresh page (see effect-lib.cjs) so the shared page stays untouched.
const DS = L.DOCSERVER_URL;

// The shared-page honest refusal (no docserver): the app refuses truthfully, the engine is
// untouched, and the refusal names the real boundary. Byte-for-byte the pre-X-DOCSERVER probe.
const fileRefusal = (id, refusal) => async (page) => {
  await L.reset(page);
  await L.setup(page, 'fixture');
  await L.tab(page, 'File');
  const d = await L.doc(page);
  L.assert(d.shapes === 4, `the sample diagram is live (${d.shapes} shapes)`);
  const st = await L.click(page, id, 15000);
  L.assert((st || '').startsWith(refusal), `the honest refusal names the boundary (${String(st).slice(0, 80)})`);
  const after = await L.doc(page);
  L.assert(after.shapes === 4 && after.page_count === 1,
    'the engine is untouched by the refused command');
};

// File > Save through the LIVE docserver: a docserver document seeded with the fixture vsdx
// is booted via ?doc_id=, a process shape is inserted, one click PUTs the app's serialized
// vsdx through the live server, and the probe reads the persisted bytes back + re-opens them.
const cmdSaveDs = async (page, L2, base) => {
  const browser = page.context().browser();
  const fixture = require('node:fs').readFileSync(
    require('node:path').join(__dirname, '..', 'tests', 'fixture', 'sample.vsdx'));
  const docId = await L.docserverDoc(page.context(), fixture);
  const { ctx, page: p } = await L.docserverPage(browser, base);
  try {
    await L.open(p, `${base}?doc_id=${encodeURIComponent(docId)}`);
    L.assert((await L.status(p)).includes('docserver document'),
      'the app booted from the live docserver document (session set)');
    await L.setup(p, 'insert process');
    const d = await L.doc(p);
    L.assert(d.shapes === 5, `the edit is live in the engine (5 shapes, got ${d.shapes})`);
    await L.tab(p, 'File');
    const st = await L.click(p, 'cmd-save', 20000);
    L.assert((st || '').startsWith('saveDocument ok'),
      `one click saved through the live docserver (${String(st).slice(0, 80)})`);
    const saved = await L.docserverContents(page.context(), docId);
    L.assert(saved.subarray(0, 2).toString('latin1') === 'PK',
      'the persisted bytes on the docserver are a vsdx zip (PK)');
    L.assert(!saved.equals(fixture),
      'the persisted bytes differ from the boot snapshot (the edit was saved)');
    await p.reload({ waitUntil: 'domcontentloaded', timeout: 30000 });
    await p.waitForFunction(
      () => (document.querySelector('.statusbar')?.textContent || '').includes('ready'),
      null, { timeout: 30000 },
    );
    const back = await L.doc(p);
    L.assert(back.shapes === 5,
      `the reload re-opened the SAVED bytes off the docserver and the edit came back (${back.shapes} shapes)`);
  } finally { await ctx.close(); }
};

// File > Export SVG/PNG against the LIVE docserver: the server's own formats table has no
// vsdx→svg and no vsdx→png pair (measured: /api/conversion/formats), so the conversion
// endpoint refuses — and the probe asserts the server's ACTUAL answer, not a fabricated one.
const exportRefusalDs = (id, verb, fmt) => async (page, L2, base) => {
  const { ctx, page: p } = await L.docserverPage(page.context().browser(), base);
  try {
    await L.open(p, base);
    await L.setup(p, 'fixture');
    await L.tab(p, 'File');
    const d = await L.doc(p);
    L.assert(d.shapes === 4, `the sample diagram is live (${d.shapes} shapes)`);
    const st = await L.click(p, id, 20000);
    L.assert((st || '').startsWith(`${verb} — convert: status UnsupportedFormat`),
      `the live docserver refuses the export honestly (${String(st).slice(0, 100)})`);
    L.assert((st || '').includes(`Conversion from vsdx to ${fmt} is not supported`),
      `the refusal quotes the server's actual answer (no vsdx→${fmt} pair)`);
    const after = await L.doc(p);
    L.assert(after.shapes === 4 && after.page_count === 1,
      'the engine is untouched by the refused export');
  } finally { await ctx.close(); }
};

const CONTROLS = [
  // ── File: the docserver round-trips — proved through the LIVE server when
  // WO_DOCSERVER_URL is set, honest refusals when it is not ──
  {
    meta: DS
      ? { key: 'File:cmd-save', verdict: 'proved',
          effect: 'docserver-backed save: a live docserver document seeded with the fixture vsdx is booted via ?doc_id=, a process shape inserted, one click — saveDocument PUTs the app\'s serialized vsdx through the live server, the bytes read back differ from the boot snapshot (a zip), and the reload from the same ?doc_id= re-opens the SAVED diagram with 5 shapes in the engine' }
      : { key: 'File:cmd-save', verdict: 'gap',
          effect: 'GAP: save needs the docserver (no docserver session on the static gate) — the probe asserts the honest refusal and an untouched 4-shape sample' },
    probe: DS ? cmdSaveDs : fileRefusal('cmd-save', 'saveDocument —'),
  },
  {
    meta: DS
      ? { key: 'File:cmd-export-svg', verdict: 'gap',
          effect: 'GAP (the server\'s own answer): the LIVE docserver has no vsdx→svg conversion — POST /api/conversion/convert answers "status UnsupportedFormat — Conversion from vsdx to svg is not supported", and no diagram render pipeline exists anywhere in the fleet to build one (the only vsdx targets the matrix has are identity flips — the x2t vsdm converter returns the bytes unchanged — and a JSON bridge dump, neither a real conversion); the probe drives the export through the live server, asserts that refusal and an untouched 4-shape sample' }
      : { key: 'File:cmd-export-svg', verdict: 'gap',
          effect: 'GAP: svg export needs the docserver conversion service (status 501 on the static gate) — the probe asserts the honest refusal and an untouched 4-shape sample' },
    probe: DS ? exportRefusalDs('cmd-export-svg', 'exportSvg', 'svg') : fileRefusal('cmd-export-svg', 'exportSvg —'),
  },
  {
    meta: DS
      ? { key: 'File:cmd-export-png', verdict: 'gap',
          effect: 'GAP (the server\'s own answer): the LIVE docserver has no vsdx→png conversion — POST /api/conversion/convert answers "status UnsupportedFormat — Conversion from vsdx to png is not supported", and no diagram render pipeline exists anywhere in the fleet to build one (the only vsdx targets the matrix has are identity flips — the x2t vsdm converter returns the bytes unchanged — and a JSON bridge dump, neither a real conversion); the probe drives the export through the live server, asserts that refusal and an untouched 4-shape sample' }
      : { key: 'File:cmd-export-png', verdict: 'gap',
          effect: 'GAP: png export needs the docserver conversion service (status 501 on the static gate) — the probe asserts the honest refusal and an untouched 4-shape sample' },
    probe: DS ? exportRefusalDs('cmd-export-png', 'exportPng', 'png') : fileRefusal('cmd-export-png', 'exportPng —'),
  },

// ── Edit: the two former host gaps are REAL hosts now (E-FORMAT-HONESTY) ──
{
  meta: { key: 'Edit:cmd-find', verdict: 'proved',
    effect: 'the plain click searches for the document\'s FIRST label ("Start" — the bar has no text field) and SELECTS the match (woProbe selection ids = ["1"], status counts it); with another shape pre-selected the same click still finds "Start" (the search is document-wide, not selection-scoped); the document is untouched and no undo entry ever lands (selection is not a mutation)' },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'fixture');
    await L.tab(page, 'Edit');
    const d = await L.doc(page);
    L.assert(d.shapes === 4, `the sample diagram is live (${d.shapes} shapes)`);
    L.assert((await L.selection(page)).count === 0, 'nothing selected before the find');
    const depth0 = (await L.render(page)).undo_depth;
    const st = await L.click(page, 'cmd-find');
    L.assert((st || '').includes('found 1 match(es) for "Start"'),
      `the plain click found the first label (${String(st).slice(0, 80)})`);
    const sel = await L.selection(page);
    L.assert(sel.count === 1 && sel.ids[0] === '1', `the match selected (${JSON.stringify(sel.ids)})`);
    L.assert((await L.render(page)).undo_depth === depth0, 'no undo entry — selection is not a mutation');
    // Document-wide, not selection-scoped: pre-select a different shape, the same click
    // still finds "Start" and selects IT.
    await L.setup(page, 'select 4');
    const st2 = await L.click(page, 'cmd-find');
    L.assert((st2 || '').includes('found 1 match(es) for "Start"'),
      `the search stays document-wide with a selection live (${String(st2).slice(0, 70)})`);
    const sel2 = await L.selection(page);
    L.assert(sel2.count === 1 && sel2.ids[0] === '1', 'the found shape is selected, not the pre-selected one');
    const after = await L.doc(page);
    L.assert(after.shapes === 4 && after.connectors === 3, 'the engine is untouched by find');
  },
},
{
  meta: { key: 'Edit:cmd-format', verdict: 'proved',
    effect: 'one click normalises EVERY shape on the page to the app\'s insert standard — all four fixture fills (#34a853 / #4285f4 / #fbbc04 / #ea4335) become #4472c4 in the ENGINE (woProbe shape reads, stroke #1f1f1f), the run reports "formatted 4 shape(s) across 1 page(s)", and one undo step restores each shape\'s own fill exactly' },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'fixture');
    await L.tab(page, 'Edit');
    const before = {};
    for (const id of ['1', '2', '3', '4']) before[id] = (await L.shape(page, id)).fill;
    const distinct = [...new Set(Object.values(before))];
    L.assert(distinct.length === 4, `the fixture carries four distinct fills (${distinct.join(',')})`);
    const st = await L.click(page, 'cmd-format');
    L.assert((st || '').includes('formatted 4 shape(s) across 1 page(s): fill #4472c4 stroke #1f1f1f width 0.01'),
      `the document-wide run reports its scope (${String(st).slice(0, 90)})`);
    for (const id of ['1', '2', '3', '4']) {
      const sh = await L.shape(page, id);
      L.assert(sh.fill === '#4472c4' && sh.stroke === '#1f1f1f',
        `shape ${id} carries the standard (fill ${sh.fill}, stroke ${sh.stroke})`);
    }
    L.assert((await L.render(page)).undo_depth === 1, 'the format is undoable (one snapshot)');
    await L.tab(page, 'Home');
    await L.click(page, 'cmd-undo');
    for (const id of ['1', '2', '3', '4']) {
      const sh = await L.shape(page, id);
      // The VSDX roundtrip uppercases hex — compare paint-equal.
      L.assert(String(sh.fill).toLowerCase() === String(before[id]).toLowerCase(),
        `undo restores shape ${id}'s own fill (${sh.fill})`);
    }
    L.assert((await L.doc(page)).shapes === 4, 'the document shape count is untouched');
  },
},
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
      'visio-leptos EFFECT results — one probe per command-bar control (30). Each probe ' +
      'sets the state the control needs through window.woSetup (the app\'s own op paths), ' +
      'drives the control through the REAL bus (a click / selectOption), and reads the ' +
      'RESULT out of the engine with window.woProbe (doc / page / shape:<id> / selection / ' +
      'connectors / layout / render). verdict "proved" = the effect was asserted in the ' +
      'engine; verdict "gap" = the control\'s effect does not exist without the docserver ' +
      '(save / svg / png export are docserver round-trips) or is deliberately not shipped ' +
      '(the find bar / document-wide format Monaco hosts) — the probe asserts the honest ' +
      'refusal and an untouched engine instead. With WO_DOCSERVER_URL set the save control ' +
      'drives the LIVE docserver (proved through the real save/reload round-trip) and the ' +
      'svg/png exports quote the server\'s own UnsupportedFormat answer (its ' +
      '/api/conversion/formats has no vsdx→svg or vsdx→png pair — E-SLIDE-VISIO re-measured ' +
      'live; the only vsdx targets the matrix has are identity flips, the x2t vsdm converter ' +
      'returns the bytes unchanged, and a JSON bridge dump, neither a real conversion, and ' +
      'no diagram render pipeline exists to build one); without the URL they ' +
      'assert the honest refusal.',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });

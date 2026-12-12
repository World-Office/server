'use strict';
// effects.cjs — THE visio-leptos effect cohort: one probe per command-bar control
// (30), each of which (1) sets the state the control needs through window.woSetup, (2)
// drives the control through the REAL bus (a click / a selectOption), and (3) reads the
// RESULT out of the engine with window.woProbe — never out of the status string alone.
//
// The 25 fluid controls live in their own gate/<name>.cjs files (standalone-runnable);
// the remaining 5 (the docserver-dependent file verbs and the two Monaco-shaped honest
// refusals) are defined here as asserted honest gaps. The full run writes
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

// The docserver-dependent file verbs: on the static gate the refusal IS the honest
// behavior — the probe asserts the refusal names the real boundary and the ENGINE is
// untouched, then records the control as an honest gap (verdict "gap").
const docserverGap = (key, id, refusal, effect) => ({
  meta: { key, verdict: 'gap', effect },
  probe: async (page) => {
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
  },
});

// An Edit-tab click whose ONLY honest answer is the capability boundary it names — the
// engine is untouched and the refusal says what is missing (Monaco hosts this port
// deliberately does not ship).
const editGap = (key, id, refusal, effect) => ({
  meta: { key, verdict: 'gap', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'fixture');
    await L.tab(page, 'Edit');
    const d = await L.doc(page);
    L.assert(d.shapes === 4, `the sample diagram is live (${d.shapes} shapes)`);
    const st = await L.click(page, id);
    L.assert((st || '').startsWith(refusal), `the honest refusal names the boundary (${String(st).slice(0, 80)})`);
    const after = await L.doc(page);
    L.assert(after.shapes === 4 && after.connectors === 3,
      'the engine is untouched by the refused command');
    L.assert((await L.render(page)).undo_depth === 0, 'no undo entry either');
  },
});

const CONTROLS = [
  // ── File: the docserver round-trips are honest gaps on the static gate ──
  docserverGap('File:cmd-save', 'cmd-save', 'saveDocument —',
    'GAP: save needs the docserver (no docserver session on the static gate) — the probe asserts the honest refusal and an untouched 4-shape sample'),
  docserverGap('File:cmd-export-svg', 'cmd-export-svg', 'exportSvg —',
    'GAP: svg export needs the docserver conversion service (status 501 on the static gate) — the probe asserts the honest refusal and an untouched 4-shape sample'),
  docserverGap('File:cmd-export-png', 'cmd-export-png', 'exportPng —',
    'GAP: png export needs the docserver conversion service (status 501 on the static gate) — the probe asserts the honest refusal and an untouched 4-shape sample'),

  // ── Edit: the two Monaco-shaped refusals are honest gaps ──
  editGap('Edit:cmd-find', 'cmd-find', 'find — no text find host',
    'GAP: no text find host in wo-visio-leptos (shape labels are edited through the engine model, not a find bar) — the probe asserts the honest refusal and an untouched engine'),
  editGap('Edit:cmd-format', 'cmd-format', 'formatDocument — no document-wide format op',
    'GAP: no document-wide format op (shapes carry their own fill/stroke) — the probe asserts the honest refusal and an untouched engine'),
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
      'visio-leptos EFFECT results — one probe per command-bar control (30). Each probe ' +
      'sets the state the control needs through window.woSetup (the app\'s own op paths), ' +
      'drives the control through the REAL bus (a click / selectOption), and reads the ' +
      'RESULT out of the engine with window.woProbe (doc / page / shape:<id> / selection / ' +
      'connectors / layout / render). verdict "proved" = the effect was asserted in the ' +
      'engine; verdict "gap" = the control\'s effect does not exist without the docserver ' +
      '(save / svg / png export are docserver round-trips) or is deliberately not shipped ' +
      '(the find bar / document-wide format Monaco hosts) — the probe asserts the honest ' +
      'refusal and an untouched engine instead.',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });

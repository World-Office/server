'use strict';
// effects.cjs — THE pdf-leptos effect cohort: one probe per command-bar control
// (20), each of which (1) sets the state the control needs through window.woSetup, (2)
// drives the control through the REAL bus (a click / a selectOption / the page-canvas
// click the tools arm), and (3) reads the RESULT out of the engine with window.woProbe —
// never out of the status string alone.
//
// The 17 fluid controls live in their own gate/<name>.cjs files (standalone-runnable);
// the remaining 3 (the docserver round-trips save/exportPdf/exportPng) are defined here
// as asserted honest gaps. The full run writes gate/effect-results.json — sorted keys,
// static strings, no timestamps — the file the multi-editor-truth ledger consumes.
//
//   usage:  node gate/effects.cjs <served-url> [Annotate:cmd-toggle-stamp ...]  (filter = skip the results write)

const path = require('node:path');
const L = require('./effect-lib.cjs');

// ── the standalone controls ──────────────────────────────────────────────────────────────
const FILES = [
  'new-document.cjs',
  'tool-highlight.cjs', 'tool-strikeout.cjs', 'tool-underline.cjs',
  'tool-textnote.cjs', 'tool-stamp.cjs', 'tool-freetext.cjs',
  'delete-annotation.cjs', 'clear-annotations.cjs',
  'zoom.cjs', 'zoom-in.cjs', 'zoom-out.cjs', 'next-page.cjs', 'prev-page.cjs',
  'toggle-thumbnails.cjs',
  'undo.cjs', 'redo.cjs',
];

// ── the inline controls ──────────────────────────────────────────────────────────────────

// The docserver-dependent file verbs: on the static gate the refusal IS the honest
// behavior — the probe asserts the refusal names the real boundary and the MODEL is
// untouched, then records the control as an honest gap (verdict "gap").
const docserverGap = (key, id, refusal, effect) => ({
  meta: { key, verdict: 'gap', effect },
  probe: async (page) => {
    await L.reset(page);
    await L.setup(page, 'place highlight 300 417');
    await L.tab(page, 'File');
    const d = await L.doc(page);
    L.assert(d.annotations === 2, `the seeded model is live (${d.annotations} annotations)`);
    await L.drainRenders(page);
    const st = await L.click(page, id, 15000);
    L.assert((st || '').startsWith(refusal), `the honest refusal names the boundary (${String(st).slice(0, 80)})`);
    const after = await L.doc(page);
    L.assert(after.page_count === 2 && after.annotations === 2,
      'the model is untouched by the refused command');
  },
});

const CONTROLS = [
  docserverGap('File:cmd-save', 'cmd-save', 'saveDocument —',
    'GAP: save needs the docserver conversion round-trip (pdf → wo-pdf-document → pdf; status 501 on the static gate) — the probe asserts the honest refusal and an untouched model'),
  docserverGap('File:cmd-export-pdf', 'cmd-export-pdf', 'exportPdf —',
    'GAP: annotated-pdf export needs the docserver conversion round-trip (status 501 on the static gate) — the probe asserts the honest refusal and an untouched model'),
  docserverGap('File:cmd-export-png', 'cmd-export-png', 'exportPng —',
    'GAP: png export needs the docserver conversion service (status 501 on the static gate) — the probe asserts the honest refusal and an untouched model'),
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
      'pdf-leptos EFFECT results — one probe per command-bar control (20). Each probe ' +
      'sets the state the control needs through window.woSetup (the fixture the boot ' +
      'opened, page moves, placements through the click handler\'s own path), drives the ' +
      'control through the REAL bus (a click / selectOption / the armed page-canvas click), ' +
      'and reads the RESULT out of the engine with window.woProbe (doc / page / annot: p:i / ' +
      'selection / layout / render). verdict "proved" = the effect was asserted in the ' +
      'engine; verdict "gap" = the control\'s effect does not exist without the docserver ' +
      '(save / annotated-pdf export / png export are conversion round-trips) — the probe ' +
      'asserts the honest refusal and an untouched model instead.',
    );
  }
  console.log(`effect cohort: ${L.passed} asserts passed, ${L.failed} failed, ${controls.length} control(s)`);
  process.exit(broken || L.failed ? 1 : 0);
})().catch((e) => { console.error('EFFECTS runtime error —', e.message); process.exit(2); });

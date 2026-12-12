'use strict';
// PDF-LEPTOS EFFECT PROBE — File > New.
// No docserver on the static gate: the command's REAL effect here is the honest LOCAL
// fallback — a fresh blank one-page pdf replaces the model, reported as unsaved. Setup
// through window.woSetup, the control driven by a REAL bus click, the result read OUT OF
// THE ENGINE with window.woProbe('doc' / 'render').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'File:cmd-new', verdict: 'proved', effect: 'the 2-page fixture + an annotation — one click — the engine holds a fresh blank one-page pdf (0 annotations), honestly reported as a LOCAL unsaved blank' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'place highlight 300 417');
  const d0 = await L.doc(page);
  L.assert(d0.page_count === 2 && d0.annotations === 2, `the seeded model is live (${d0.page_count} pages, ${d0.annotations} annots)`);
  await L.tab(page, 'File');
  // Let pdf.js settle first: an async render failure would otherwise land on the status
  // line AFTER the command's sentence (both honest; the MODEL is the proof below).
  await L.drainRenders(page);
  const st = await L.click(page, 'cmd-new', 15000);
  L.assert((st || '').includes('blank local pdf'), `the fallback is honest ("${String(st).slice(0, 80)}")`);
  // The model swap is async (the docserver probe runs first) — wait for it, then assert.
  await page.waitForFunction(
    () => { try { return JSON.parse(window.woProbe('doc')).page_count === 1; } catch { return false; } },
    null, { timeout: 10000 },
  );
  const d = await L.doc(page);
  L.assert(d.page_count === 1, `one page (${d.page_count})`);
  L.assert(d.annotations === 0, `the engine holds NO annotations (${d.annotations})`);
  L.assert((await L.render(page)).undo_depth === 0, 'the fresh document has no history');
  L.assert((await L.render(page)).session === null, 'the blank pdf is unsaved (no docserver session)');
};

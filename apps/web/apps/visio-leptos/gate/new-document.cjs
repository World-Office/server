'use strict';
// VISIO-LEPTOS EFFECT PROBE — File > New.
// No docserver on the static gate: the command's REAL effect here is the honest LOCAL
// fallback — a fresh blank one-page diagram replaces the engine's document, reported as
// unsaved. Setup through window.woSetup, the control driven by a REAL bus click, the
// result read OUT OF THE ENGINE with window.woProbe('doc' / 'render').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'File:cmd-new', verdict: 'proved', effect: 'the 4-shape sample loaded — one click — the engine holds a fresh blank one-page diagram (0 shapes), honestly reported as a LOCAL unsaved blank' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture');
  const d0 = await L.doc(page);
  L.assert(d0.shapes === 4, `the sample is live (${d0.shapes} shapes)`);
  await L.tab(page, 'File');
  const st = await L.click(page, 'cmd-new', 15000);
  L.assert((st || '').includes('blank local diagram'), `the fallback is honest ("${String(st).slice(0, 80)}")`);
  const d = await L.doc(page);
  L.assert(d.page_count === 1, `one page (${d.page_count})`);
  L.assert(d.shapes === 0, `the engine holds NO shapes (${d.shapes})`);
  L.assert((await L.render(page)).undo_depth === 0, 'the fresh document has no history');
  L.assert((await L.render(page)).session === null, 'the blank diagram is unsaved (no docserver session)');
};

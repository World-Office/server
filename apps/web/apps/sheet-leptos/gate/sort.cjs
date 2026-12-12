'use strict';
// SHEET-LEPTOS EFFECT PROBE — Data > Sort (by first column).
// A single-cell selection sorts the used block by the first column — the VALUES move in the engine.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Data:cmd-sort', verdict: 'proved', effect: 'column d,c,a,b — after one click the engine holds a,b,c,d in A1:A4' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 d', 'set A2 c', 'set A3 a', 'set A4 b');
  await L.tab(page, 'Data');
  await L.click(page, 'cmd-sort');
  const m = await L.probe(page, 'model');
  const c = m.sheets[0].cells;
  L.assert(c.A1 && c.A1.raw === 'a' && c.A2.raw === 'b' && c.A3.raw === 'c' && c.A4.raw === 'd',
    `sorted ascending in the engine (${['A1','A2','A3','A4'].map((k) => c[k] && c[k].raw).join(',')})`);
};

if (require.main === module) L.solo(__filename, module.exports);

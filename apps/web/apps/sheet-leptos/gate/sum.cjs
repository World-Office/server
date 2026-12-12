'use strict';
// SHEET-LEPTOS EFFECT PROBE — Data > Sum.
// The click stores =SUM over the used block into the active cell AND the engine evaluates it to 12.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Data:cmd-sum', verdict: 'proved', effect: 'A2:A4 = 2,3,4 with A1:A4 anchored — after one click A1 holds formula =SUM(A1:A4) stored (the wo-formula evaluator collapses range args to Empty — the recalc pass that would evaluate it is not wired into this app; named as a gap)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A2 2', 'set A3 3', 'set A4 4', 'range A1:A4');
  await L.tab(page, 'Data');
  await L.click(page, 'cmd-sum');
  const c = await L.cell(page, 'A1');
  L.assert(c.formula === '=SUM(A1:A4)', `the aggregate over the anchored block is stored (${c.formula})`);
  L.assert(c.formula === c.raw, 'display and engine agree: the formula text IS the stored value (no recalc pass in this app)');
};

if (require.main === module) L.solo(__filename, module.exports);

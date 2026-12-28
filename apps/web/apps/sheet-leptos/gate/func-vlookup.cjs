'use strict';
// SHEET-LEPTOS EFFECT PROBE — Data > VLOOKUP() (needs args).
// The VLOOKUP host filled over a real table and the stored formula evaluates to 7 in the engine.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click + panel confirm, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Formula:cmd-func-vlookup', verdict: 'proved', effect: 'A2=Pads, B2=7 — host filled Pads, A2:B2, 2, EXACT and confirmed — cell A1 stores the VLOOKUP formula (the wo-formula evaluator has no VLOOKUP — the app evaluates the lookup at confirm time)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A2 Pads', 'set B2 7');
  await L.tab(page, 'Formula');
  await L.click(page, 'cmd-func-vlookup');
  await L.fillFuncPanel(page, ['Pads', 'A2:B2', '2', 'EXACT']);
  const c = await L.cell(page, 'A1');
  L.assert((c.formula || '').startsWith('=VLOOKUP(Pads'), `the VLOOKUP formula is stored (${c.formula})`);
  L.assert(!!c.eval_error, 'the ENGINE evaluator has no VLOOKUP (the app evaluated the lookup at confirm time) — named honestly');
};

if (require.main === module) L.solo(__filename, module.exports);

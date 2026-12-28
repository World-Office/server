'use strict';
// SHEET-LEPTOS EFFECT PROBE — Data > IF() (needs args).
// The arguments host opened from the click, filled through the panel, and the stored IF() evaluates to 1 in the engine.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click + panel confirm, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Formula:cmd-func-if', verdict: 'proved', effect: 'B2=12 — host filled B2>10,1,0 and confirmed — cell A1 holds formula IF(B2>10,1,0), evaluated to 1' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set B2 12');
  await L.tab(page, 'Formula');
  await L.click(page, 'cmd-func-if');
  await L.fillFuncPanel(page, ['B2>10', '1', '0']);
  const c = await L.cell(page, 'A1');
  L.assert((c.formula || '').replace(/^=/, '') === 'IF(B2>10,1,0)', `the IF() is stored (${c.formula})`);
  L.assert(c.eval === '1', `the engine evaluates it to 1 (${c.eval})`);
};

if (require.main === module) L.solo(__filename, module.exports);

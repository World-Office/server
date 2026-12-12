'use strict';
// SHEET-LEPTOS EFFECT PROBE — Edit > Undo.
// Undo walks the REAL history: the last typed cell disappears from the engine, the earlier one survives.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-undo', verdict: 'proved', effect: 'typed A1=5 then A2=6 — one undo click — A2 is empty in the engine again, A1 still 5' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 5', 'set A2 6');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-undo');
  const a2 = await L.cell(page, 'A2');
  L.assert(a2.empty || a2.raw === '', `A2 is gone from the engine (${a2.raw})`);
  const a1 = await L.cell(page, 'A1');
  L.assert(a1.raw === '5', `A1 survived the undo (${a1.raw})`);
};

if (require.main === module) L.solo(__filename, module.exports);

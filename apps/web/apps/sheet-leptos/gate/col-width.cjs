'use strict';
// SHEET-LEPTOS EFFECT PROBE — View > Column width.
// The width lands in the ENGINE (col A, 12 chars = 84 pt) — read from the sheet model.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus select, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-col-width', verdict: 'proved', effect: 'select value=12 with A1 active — the engine holds col_widths A = 84 pt' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 x');
  await L.tab(page, 'View');
  await L.choose(page, 'cmd-col-width', '12');
  const s = await L.probe(page, 'sheet');
  L.assert(s.col_widths && s.col_widths.A === 84, `col A is 84 pt in the engine (${s.col_widths && s.col_widths.A})`);
};

if (require.main === module) L.solo(__filename, module.exports);

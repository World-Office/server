'use strict';
// SHEET-LEPTOS EFFECT PROBE — Sheets > Insert sheet.
// The workbook gains a second sheet named Sheet2 — read from the model.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Sheets:cmd-sheet-add', verdict: 'proved', effect: 'one click — the engine holds 2 sheets, the new one named Sheet2' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Sheets');
  await L.click(page, 'cmd-sheet-add');
  const sheets = await L.probe(page, 'sheets');
  L.assert(sheets.length === 2, `2 sheets in the engine (${sheets.length})`);
  L.assert(sheets[1].name === 'Sheet2', `the new sheet is Sheet2 (${sheets[1].name})`);
};

if (require.main === module) L.solo(__filename, module.exports);

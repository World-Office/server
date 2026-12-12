'use strict';
// SHEET-LEPTOS EFFECT PROBE — Sheets > Delete sheet.
// The sweep's state-empty refusal turned into a proof: insert a second sheet first (a real click), then delete, and the workbook is back to one sheet.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Sheets:cmd-sheet-del', verdict: 'proved', effect: 'insert click then delete click — the engine is back to 1 sheet (Sheet2, the survivor)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Sheets');
  await L.click(page, 'cmd-sheet-add');
  L.assert((await L.probe(page, 'sheets')).length === 2, 'the setup insert landed (2 sheets)');
  await L.click(page, 'cmd-sheet-del');
  const sheets = await L.probe(page, 'sheets');
  L.assert(sheets.length === 1, `1 sheet left in the engine (${sheets.length})`);
  L.assert(sheets[0].name === 'Sheet2', `the survivor is Sheet2 (${sheets[0].name})`);
};

if (require.main === module) L.solo(__filename, module.exports);

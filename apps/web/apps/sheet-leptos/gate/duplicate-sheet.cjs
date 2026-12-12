'use strict';
// SHEET-LEPTOS EFFECT PROBE — Sheets > Duplicate sheet.
// The copy carries the name suffix AND the CELLS of the source sheet.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Sheets:cmd-sheet-dup', verdict: 'proved', effect: 'A1=7 — one click — the engine holds a second sheet "Sheet1 (copy)" whose A1 is 7' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 7');
  await L.tab(page, 'Sheets');
  await L.click(page, 'cmd-sheet-dup');
  const sheets = await L.probe(page, 'sheets');
  L.assert(sheets.length === 2, `2 sheets in the engine (${sheets.length})`);
  L.assert(sheets[1].name === 'Sheet1 (copy)', `the copy is named "Sheet1 (copy)" (${sheets[1].name})`);
  const m = await L.probe(page, 'model');
  L.assert(m.sheets[1].cells.A1 && m.sheets[1].cells.A1.raw === '7', 'the copy carries A1=7');
};

if (require.main === module) L.solo(__filename, module.exports);

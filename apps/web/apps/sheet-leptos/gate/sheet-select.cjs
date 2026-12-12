'use strict';
// SHEET-LEPTOS EFFECT PROBE — Sheets > Sheet select.
// The combo switches the ACTIVE sheet — read from the engine, not the tab strip.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus select, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Sheets:cmd-sheet-select', verdict: 'proved', effect: 'insert click then select value=2 — the engine reports sheet index 1 active' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Sheets');
  await L.click(page, 'cmd-sheet-add');
  await L.choose(page, 'cmd-sheet-select', '2');
  const sel = await L.probe(page, 'selected');
  L.assert(sel.sheet_index === 1, `the engine reports sheet index 1 active (${sel.sheet_index})`);
  const sheets = await L.probe(page, 'sheets');
  L.assert(sheets[1].active === true, 'the sheet list marks sheet 2 active');
};

if (require.main === module) L.solo(__filename, module.exports);

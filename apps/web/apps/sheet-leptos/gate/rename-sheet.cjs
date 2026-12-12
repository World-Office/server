'use strict';
// SHEET-LEPTOS EFFECT PROBE — Sheets > Rename sheet.
// The plain click renames the ACTIVE sheet to the next free Sheet<n> — the name changes in the engine.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Sheets:cmd-sheet-rename', verdict: 'proved', effect: 'one click — the engine holds sheet Sheet2 where Sheet1 was' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Sheets');
  await L.click(page, 'cmd-sheet-rename');
  const sheets = await L.probe(page, 'sheets');
  L.assert(sheets[0].name === 'Sheet2', `the engine holds the new name (${sheets[0].name})`);
};

if (require.main === module) L.solo(__filename, module.exports);

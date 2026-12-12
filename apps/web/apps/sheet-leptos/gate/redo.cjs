'use strict';
// SHEET-LEPTOS EFFECT PROBE — Edit > Redo.
// Redo re-applies the undone state — the typed cell is back in the engine.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-redo', verdict: 'proved', effect: 'undo click then redo click — A2=6 is back in the engine' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 5', 'set A2 6');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-undo');
  const gone = await L.cell(page, 'A2');
  L.assert(gone.empty || gone.raw === '', 'the undo landed (A2 empty)');
  await L.click(page, 'cmd-redo');
  const back = await L.cell(page, 'A2');
  L.assert(back.raw === '6', `A2 is back in the engine (${back.raw})`);
};

if (require.main === module) L.solo(__filename, module.exports);

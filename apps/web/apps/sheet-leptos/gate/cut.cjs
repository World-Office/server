'use strict';
// SHEET-LEPTOS EFFECT PROBE — Edit > Cut.
// Cut clears the SOURCE cells in the engine and loads the clipboard.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-cut', verdict: 'proved', effect: 'A1=9, A2=8, range A1:A2 — one click — both cells are empty in the engine and the clipboard holds the block' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 9', 'set A2 8', 'range A1:A2');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-cut');
  const a1 = await L.cell(page, 'A1');
  const a2 = await L.cell(page, 'A2');
  L.assert((a1.empty || a1.raw === '') && (a2.empty || a2.raw === ''), 'cut cleared the source cells in the engine');
  const r = await L.probe(page, 'render');
  L.assert(r.clipboard && r.clipboard.filled === 2, `the clipboard holds the cut block (${JSON.stringify(r.clipboard)})`);
};

if (require.main === module) L.solo(__filename, module.exports);

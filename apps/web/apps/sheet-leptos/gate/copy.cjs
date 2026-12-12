'use strict';
// SHEET-LEPTOS EFFECT PROBE — Edit > Copy.
// The session clipboard holds the COPIED BLOCK in the engine-side app state, and the cells stay put.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-copy', verdict: 'proved', effect: 'A1=9, A2=8, range A1:A2 — one click — the clipboard holds a 2x1 block (first 9) and the cells are intact' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 9', 'set A2 8', 'range A1:A2');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-copy');
  const r = await L.probe(page, 'render');
  L.assert(r.clipboard && r.clipboard.rows === 2 && r.clipboard.filled === 2, `the clipboard holds the 2x1 block (${JSON.stringify(r.clipboard)})`);
  L.assert(r.clipboard.first === '9', `the first copied value is 9 (${r.clipboard.first})`);
  const a1 = await L.cell(page, 'A1');
  L.assert(a1.raw === '9', 'copy keeps the source cells');
};

if (require.main === module) L.solo(__filename, module.exports);

'use strict';
// SHEET-LEPTOS EFFECT PROBE — Edit > Paste.
// The clipboard block lands at the active cell in the engine.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-paste', verdict: 'proved', effect: 'copy A1:A2 (9,8), active B5 — one paste click — B5=9 and B6=8 in the engine' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 9', 'set A2 8', 'range A1:A2');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-copy');
  await L.setup(page, 'active B5');
  await L.click(page, 'cmd-paste');
  const b5 = await L.cell(page, 'B5');
  const b6 = await L.cell(page, 'B6');
  L.assert(b5.raw === '9' && b6.raw === '8', `the block landed at B5:B6 (${b5.raw},${b6.raw})`);
};

if (require.main === module) L.solo(__filename, module.exports);

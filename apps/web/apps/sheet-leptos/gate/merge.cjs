'use strict';
// SHEET-LEPTOS EFFECT PROBE — Home > Merge cells.
// The sweep's state-empty refusal ("select more than one cell to merge") turned into a proof: woSetup anchors a real 2x2 selection, one click, the engine holds the merge range.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-merge-cells', verdict: 'proved', effect: 'A1:B2 anchored via setup, one click — the engine holds merges ["A1:B2"]' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 top-left', 'set B2 other', 'range A1:B2');
  await L.tab(page, 'Home');
  const before = await L.probe(page, 'sheet');
  L.assert(before.merges.length === 0, `no merges before the click (${JSON.stringify(before.merges)})`);
  await L.click(page, 'cmd-merge-cells');
  const after = await L.probe(page, 'sheet');
  L.assert(after.merges.includes('A1:B2'), `the merge range is in the engine (${JSON.stringify(after.merges)})`);
};

if (require.main === module) L.solo(__filename, module.exports);

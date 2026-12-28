'use strict';
// SHEET-LEPTOS EFFECT PROBE — Insert > Pivot table.
// The sweep's "pivot needs a data block with a header row" refusal turned into a proof: type the block first, one click, and the pivot block with the grouped SUM lands below the data.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Insert:cmd-pivot-table', verdict: 'proved', effect: 'Item/Qty block with Apples 2+4 — after one click the engine holds a pivot block below the data whose Sum of Qty is 6' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 Item', 'set B1 Qty', 'set A2 Apples', 'set B2 2', 'set A3 Pears', 'set B3 3', 'set A4 Apples', 'set B4 4');
  await L.tab(page, 'Insert');
  await L.click(page, 'cmd-pivot-table');
  const m = await L.probe(page, 'model');
  const cells = m.sheets[0].cells;
  const below = Object.entries(cells).filter(([ref]) => parseInt(ref.replace(/[^0-9]/g, ''), 10) >= 6);
  L.assert(below.length >= 3, `the pivot wrote a block below the data (${below.length} cells at row 6+)`);
  L.assert(below.some(([, c]) => c.value === '6'), 'the grouped Sum of Qty (Apples 2+4) is 6 in the engine');
  L.assert(below.some(([, c]) => c.raw === 'Apples'), 'the group key Apples is in the pivot block');
  L.assert(below.some(([, c]) => /Sum of/.test(c.raw)), 'the pivot header names the value field');
};

if (require.main === module) L.solo(__filename, module.exports);

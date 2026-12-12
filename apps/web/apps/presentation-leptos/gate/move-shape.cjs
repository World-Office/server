'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Nudge selected (moveShape).
// The sweep's state-empty refusal ("select a shape first") turned into a proof: woSetup
// selects a real shape, one click, the shape's POSITION moves by the nudge step in the
// engine. Setup goes through window.woSetup, the control is driven by a REAL bus click, and
// the result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-move-shape', verdict: 'proved', effect: 'shape 2 selected — one nudge click — shape 2 x_in grows by exactly 0.5 in the engine (y untouched)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture', 'select 2');
  await L.tab(page, 'Home');
  const before = await L.shape(page, '2');
  L.assert(before.missing !== true, 'shape 2 exists in the engine');
  await L.click(page, 'cmd-move-shape');
  const after = await L.shape(page, '2');
  const dx = after.x_in - before.x_in;
  L.assert(Math.abs(dx - 0.5) < 1e-9, `shape 2 moved +0.5 in in x (${before.x_in} -> ${after.x_in})`);
  L.assert(Math.abs(after.y_in - before.y_in) < 1e-9, 'y is untouched by the nudge');
  L.assert((await L.selection(page)).ids.includes('2'), 'the shape stays selected');
};

if (require.main === module) L.solo(__filename, module.exports);

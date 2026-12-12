'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Nudge selected.
// One click moves the selected shape's REAL geometry +0.5 in right (the bar button's
// default nudge). Setup through window.woSetup, the control driven by a REAL bus click,
// the result read OUT OF THE ENGINE with window.woProbe.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-move', verdict: 'proved', effect: 'Rectangle.1 selected — one click — the shape x moves +0.5 in in the engine (y untouched), the move is undoable' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  const empty = await L.click(page, 'cmd-move', 3000);
  L.assert((empty || '').includes('select a shape first'), `the empty selection is refused honestly ("${String(empty).slice(0, 60)}")`);
  await L.setup(page, 'insert rectangle');
  await L.tab(page, 'Home');
  const before = await L.shape(page, '1');
  await L.click(page, 'cmd-move');
  const after = await L.shape(page, '1');
  L.assert(after.x_in === before.x_in + 0.5, `x moved +0.5 in (${before.x_in} → ${after.x_in})`);
  L.assert(after.y_in === before.y_in, `y untouched (${after.y_in})`);
  L.assert(after.fill === before.fill, 'nothing else moved');
  L.assert((await L.render(page)).undo_depth === 2, 'insert + move are both undoable');
};

'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Redo.
// One click re-applies exactly the undone mutation — the shape is back with the SAME id.
// Setup through window.woSetup, the control driven by a REAL bus click, the result read
// OUT OF THE ENGINE with window.woProbe.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-redo', verdict: 'proved', effect: 'insert then undo — one redo click — the engine holds the ellipse again with the same id and redo is exhausted' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'insert ellipse');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-undo');
  L.assert((await L.doc(page)).shapes === 0, 'the undo landed (0 shapes)');
  await L.click(page, 'cmd-redo');
  const d = await L.doc(page);
  L.assert(d.shapes === 1, `the shape is back (${d.shapes} shape(s))`);
  const sh = await L.shape(page, '1');
  L.assert(sh.name === 'Ellipse.1', `the SAME shape returned (${sh.name})`);
  const r = await L.render(page);
  L.assert(r.redo_depth === 0, `redo is exhausted (${r.redo_depth})`);
  L.assert(r.undo_depth === 1, `and the state is undoable again (${r.undo_depth})`);
};

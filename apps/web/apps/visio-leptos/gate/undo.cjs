'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Undo.
// One click restores the engine's PREVIOUS serialized state — the inserted shape is really
// gone again. Setup through window.woSetup, the control driven by a REAL bus click, the
// result read OUT OF THE ENGINE with window.woProbe (shape census + history depths).
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-undo', verdict: 'proved', effect: 'an ellipse inserted — one undo click — the engine holds 0 shapes again with the history moved to redo (depth 1); the nothing-to-undo refusal is honest' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Home');
  const refused = await L.click(page, 'cmd-undo', 3000);
  L.assert((refused || '').includes('nothing to undo'), `the empty history refuses honestly ("${String(refused).slice(0, 60)}")`);
  await L.setup(page, 'insert ellipse');
  L.assert((await L.doc(page)).shapes === 1, 'the seed ellipse is in the engine');
  await L.click(page, 'cmd-undo');
  const d = await L.doc(page);
  L.assert(d.shapes === 0, `the shape is gone again (${d.shapes} shapes)`);
  const r = await L.render(page);
  L.assert(r.undo_depth === 0, `undo is exhausted (${r.undo_depth})`);
  L.assert(r.redo_depth === 1, `the undone state waits in redo (${r.redo_depth})`);
};

'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Delete selected.
// One click removes the selected shape from the ENGINE — and its glued connector goes
// with it. Setup through window.woSetup, the control driven by a REAL bus click, the
// result read OUT OF THE ENGINE with window.woProbe.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-delete', verdict: 'proved', effect: 'two connected shapes, one selected — one click — the shape is missing from the engine AND its glued connector is gone; the empty-selection refusal is honest' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  const empty = await L.click(page, 'cmd-delete', 3000);
  L.assert((empty || '').includes('select a shape first'), `the empty selection is refused honestly ("${String(empty).slice(0, 60)}")`);
  L.assert((await L.doc(page)).shapes === 0, 'the refused delete left the engine untouched');
  // Two shapes + a glued connector (the connect click is the anchor; connectShapes is
  // probed on its own in connect-shapes.cjs).
  await L.setup(page, 'insert rectangle', 'insert ellipse', 'select 1,2');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-connect');
  L.assert((await L.connectors(page)).count === 1, 'the anchor connector landed');
  await L.setup(page, 'select 1');
  await L.click(page, 'cmd-delete');
  const d = await L.doc(page);
  L.assert(d.shapes === 1, `one shape left (${d.shapes})`);
  L.assert((await L.shape(page, '1')).missing === true, 'shape 1 is missing from the engine');
  L.assert((await L.connectors(page)).count === 0, 'the glued connector went with its shape');
  L.assert((await L.selection(page)).count === 0, 'the selection cleared');
};

'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Duplicate selected.
// One click clones the selected shape in the ENGINE: fresh id, "(copy)" name, down-right
// offset, and the COPY becomes the selection. Setup through window.woSetup, the control
// driven by a REAL bus click, the result read OUT OF THE ENGINE with window.woProbe.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-duplicate', verdict: 'proved', effect: 'Rectangle.2 selected — one click — the engine holds a third shape Rectangle.2 (copy) with a fresh id at the +1.25/-0.6 in offset, and the copy is the selection' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  const empty = await L.click(page, 'cmd-duplicate', 3000);
  L.assert((empty || '').includes('select exactly 1 shape'), `the empty selection is refused honestly ("${String(empty).slice(0, 60)}")`);
  L.assert((await L.doc(page)).shapes === 0, 'the refused duplicate left the engine untouched');
  await L.setup(page, 'insert rectangle', 'insert rectangle');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-duplicate');
  const d = await L.doc(page);
  L.assert(d.shapes === 3, `two inserts + the duplicate (${d.shapes} shapes)`);
  const orig = await L.shape(page, '2');
  const copy = await L.shape(page, '3');
  L.assert(copy.name === 'Rectangle.2 (copy)', `the copy name ("${copy.name}")`);
  L.assert(copy.x_in === orig.x_in + 1.25, `offset half a footprint right (${copy.x_in})`);
  L.assert(Math.abs(copy.y_in - (orig.y_in - 0.6)) < 1e-9, `and half a footprint up (${copy.y_in})`);
  L.assert(copy.w_in === orig.w_in && copy.fill === orig.fill, 'the geometry and fill travel with the copy');
  const sel = await L.selection(page);
  L.assert(sel.ids[0] === '3', 'the COPY is selected (like every insert)');
};

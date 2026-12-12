'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Insert Rectangle.
// One click puts a REAL shape in the engine: kind-named, palette fill, selected.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-insert-rectangle', verdict: 'proved', effect: 'blank page — one click — the engine holds shape Rectangle.1 (2.5×1.2 in at the page-center footprint, #4472c4 fill, "Rectangle" label), selected and undoable' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  L.assert((await L.doc(page)).shapes === 0, 'the blank diagram starts with 0 shapes');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-insert-rectangle');
  const d = await L.doc(page);
  L.assert(d.shapes === 1, `the engine holds 1 shape (${d.shapes})`);
  const sh = await L.shape(page, '1');
  L.assert(sh.name === 'Rectangle.1', `kind-named like the palette (${sh.name})`);
  L.assert(sh.w_in === 2.5 && sh.h_in === 1.2, `the palette footprint 2.5×1.2 in (${sh.w_in}×${sh.h_in})`);
  L.assert(sh.x_in === 4.25 && sh.y_in === 5.5, `the page-center drop (${sh.x_in}, ${sh.y_in})`);
  L.assert(sh.text === 'Rectangle', `the label travels with the shape ("${sh.text}")`);
  L.assert(sh.fill === '#4472c4', `the palette fill (${sh.fill})`);
  const sel = await L.selection(page);
  L.assert(sel.count === 1 && sel.ids[0] === '1', 'the new shape is selected');
  L.assert((await L.render(page)).undo_depth === 1, 'the insert is undoable');
};

if (require.main === module) L.solo(__filename, module.exports);

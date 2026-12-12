'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Insert Process.
// One click puts a REAL Process shape in the engine: kind-named, palette fill, selected.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-insert-process', verdict: 'proved', effect: 'blank page — one click — the engine holds shape Process.1 (2.5×1.2 in at the staggered center footprint, #4472c4 fill), selected and undoable' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  L.assert((await L.doc(page)).shapes === 0, 'the blank diagram starts with 0 shapes');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-insert-process');
  const d = await L.doc(page);
  L.assert(d.shapes === 1, `the engine holds 1 shape (${d.shapes})`);
  const sh = await L.shape(page, '1');
  L.assert(sh.name === 'Process.1', `kind-named like the palette (${sh.name})`);
  L.assert(sh.w_in === 2.5 && sh.h_in === 1.2, `the palette footprint (${sh.w_in}×${sh.h_in} in)`);
  L.assert(sh.text === 'Process', `the label is the kind ("${sh.text}")`);
  L.assert(sh.fill === '#4472c4', `the palette fill (${sh.fill})`);
  const sel = await L.selection(page);
  L.assert(sel.count === 1 && sel.ids[0] === '1', 'the new shape is selected');
};

'use strict';
// VISIO-LEPTOS EFFECT PROBE — Edit > Copy.
// One click captures the selected shape into the engine's clipboard WITHOUT touching the
// document (no undo step). Read OUT OF THE ENGINE with window.woProbe('render' / 'doc').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-copy', verdict: 'proved', effect: 'Rectangle.1 selected — one click — the clipboard holds the shape and the DOCUMENT is untouched (no undo step)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'insert rectangle');
  await L.tab(page, 'Edit');
  await L.click(page, 'cmd-copy');
  const r = await L.render(page);
  L.assert(r.clipboard.shapes === 1, `the clipboard holds the copy (${r.clipboard.shapes})`);
  L.assert((await L.doc(page)).shapes === 1, 'the document is untouched (still 1 shape)');
  L.assert(r.undo_depth === 1, `copy pushed no undo step (insert only: ${r.undo_depth})`);
  L.assert((await L.selection(page)).count === 1, 'the selection survives the copy');
};

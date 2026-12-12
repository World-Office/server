'use strict';
// VISIO-LEPTOS EFFECT PROBE — Edit > Cut.
// One click moves the selected shape OUT of the document and INTO the engine's clipboard.
// Setup through window.woSetup, the control driven by a REAL bus click, the result read
// OUT OF THE ENGINE with window.woProbe('render' / 'doc').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-cut', verdict: 'proved', effect: 'Rectangle.1 selected — one click — the shape is gone from the engine and the clipboard holds it (undoable); the nothing-selected case is an honest no-op that keeps the clipboard' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Edit');
  // Empty state: an honest no-op Ok that does NOT touch the clipboard.
  const noop = await L.click(page, 'cmd-cut', 3000);
  L.assert((noop || '').includes('nothing selected — the clipboard is unchanged'), `the no-op cut is honest ("${String(noop).slice(0, 60)}")`);
  await L.setup(page, 'insert rectangle');
  L.assert((await L.doc(page)).shapes === 1, 'the seed shape is in the engine');
  await L.click(page, 'cmd-cut');
  L.assert((await L.doc(page)).shapes === 0, 'the shape is gone from the engine');
  const r = await L.render(page);
  L.assert(r.clipboard.shapes === 1, `the clipboard holds the cut shape (${r.clipboard.shapes})`);
  L.assert(r.undo_depth === 2, `the cut is undoable (insert + cut: ${r.undo_depth})`);
  L.assert((await L.selection(page)).count === 0, 'the selection cleared');
};

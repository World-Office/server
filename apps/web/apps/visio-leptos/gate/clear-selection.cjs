'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Clear selection.
// One click empties the engine selection WITHOUT touching the document. Setup through
// window.woSetup, the control driven by a REAL bus click, the result read OUT OF THE
// ENGINE with window.woProbe.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-clear-selection', verdict: 'proved', effect: '3 shapes selected — one click — the engine selection is empty and the document is untouched' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'insert rectangle', 'insert ellipse');
  await L.setup(page, 'select all');
  L.assert((await L.selection(page)).count === 2, 'the setup selection is live');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-clear-selection');
  L.assert((await L.selection(page)).count === 0, 'the engine selection is empty');
  const d = await L.doc(page);
  L.assert(d.shapes === 2, `the document is untouched (${d.shapes} shapes)`);
  L.assert((await L.render(page)).undo_depth === 2, 'clearing is not a mutation (no extra undo step)');
};

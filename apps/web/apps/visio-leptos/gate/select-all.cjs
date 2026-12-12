'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Select all.
// One click selects every shape on page 1 IN THE ENGINE (ids + records, overlay included).
// Setup through window.woSetup, the control driven by a REAL bus click, the result read
// OUT OF THE ENGINE with window.woProbe.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-select-all', verdict: 'proved', effect: 'three shapes on page 1 — one click — the engine selection holds all 3 ids with their full records' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  L.assert((await L.selection(page)).count === 0, 'nothing selected at boot');
  await L.setup(page, 'insert rectangle', 'insert process', 'insert decision');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-select-all');
  const sel = await L.selection(page);
  L.assert(sel.count === 3, `the engine selection holds 3 shapes (${sel.count})`);
  L.assert(JSON.stringify(sel.ids) === JSON.stringify(['1', '2', '3']), `the model-order ids (${sel.ids})`);
  L.assert(sel.shapes.every((s) => s.w_in === 2.5), 'each carries its full record');
  const d = await L.doc(page);
  L.assert(d.shapes === 3, `the document itself is untouched (${d.shapes} shapes)`);
};

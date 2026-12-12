'use strict';
// VISIO-LEPTOS EFFECT PROBE — Home > Connect the 2 selected shapes.
// One click glues a REAL connector edge into the engine between the two selected shapes.
// Setup through window.woSetup, the control driven by a REAL bus click, the result read
// OUT OF THE ENGINE with window.woProbe — this is the sweep's state-empty refusal
// ("select exactly 2 shapes to connect") turned into a proof by setting the state up.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-connect', verdict: 'proved', effect: 'two shapes selected — one click — the engine holds a connector edge 1→2 on page 1 (the glue graph); the empty and one-shape refusals are honest' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Home');
  const refused0 = await L.click(page, 'cmd-connect', 3000);
  L.assert((refused0 || '').includes('select exactly 2 shapes to connect (0 selected)'), `the empty selection is refused honestly ("${String(refused0).slice(0, 70)}")`);
  await L.setup(page, 'insert rectangle');
  const refused1 = await L.click(page, 'cmd-connect', 3000);
  L.assert((refused1 || '').includes('(1 selected)'), `one shape still refuses ("${String(refused1).slice(0, 60)}")`);
  L.assert((await L.connectors(page)).count === 0, 'nothing glued yet');
  await L.setup(page, 'insert ellipse', 'select 1,2');
  await L.click(page, 'cmd-connect');
  const g = await L.connectors(page);
  L.assert(g.count === 1, `the engine holds 1 connector (${g.count})`);
  const e = g.edges[0];
  L.assert(e.from === '1' && e.to === '2', `the glue is 1→2 (${e.from}→${e.to})`);
  L.assert(e.page === 0, 'the edge lives on page 1');
  L.assert((await L.doc(page)).connectors === 1, 'the doc arm counts it too');
};

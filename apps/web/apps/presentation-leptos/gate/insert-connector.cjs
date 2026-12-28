'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Insert > Straight Connector.
// One click puts a REAL connector shape in the engine: straight geometry, an end arrow.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Insert:cmd-insert-connector-straight', verdict: 'proved', effect: 'blank slide — one click — the engine holds a straight connector with an end arrow and the default stroke fill' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Insert');
  await L.click(page, 'cmd-insert-connector-straight');
  const s = await L.slide(page);
  L.assert(s.shapes_detail.length === 1, `the engine holds 1 shape (${s.shapes_detail.length})`);
  const sh = s.shapes_detail[0];
  L.assert(sh.kind === 'connector', `the shape is a connector (${sh.kind})`);
  L.assert(sh.connector_type === 'straightConnector1', `straight geometry (${sh.connector_type})`);
  L.assert(sh.end_arrow === true && sh.start_arrow === false, `arrow on the end only (start=${sh.start_arrow}, end=${sh.end_arrow})`);
  L.assert(sh.fill === '#333333', `the default stroke fill (${sh.fill})`);
  L.assert((await L.selection(page)).count === 1, 'the new connector is selected');
};

if (require.main === module) L.solo(__filename, module.exports);

'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Insert > Chart.
// The chart STUB is a real shape in the engine (kind chart, the palette default type).
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Insert:cmd-insert-chart', verdict: 'proved', effect: 'blank slide — one click — the engine holds a chart shape (type bar) with real bounds and it is selected' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Insert');
  await L.click(page, 'cmd-insert-chart');
  const s = await L.slide(page);
  L.assert(s.shapes_detail.length === 1, `the engine holds 1 shape (${s.shapes_detail.length})`);
  const sh = s.shapes_detail[0];
  L.assert(sh.kind === 'chart', `the shape is a chart (${sh.kind})`);
  L.assert(sh.chart_type === 'bar', `the palette default type (${sh.chart_type})`);
  L.assert(sh.w_in > 0 && sh.h_in > 0, `it has real bounds (${sh.w_in}x${sh.h_in} in)`);
  L.assert((await L.selection(page)).count === 1, 'the new chart is selected');
};

if (require.main === module) L.solo(__filename, module.exports);

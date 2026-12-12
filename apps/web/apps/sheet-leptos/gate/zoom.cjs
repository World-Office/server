'use strict';
// SHEET-LEPTOS EFFECT PROBE — View > Zoom.
// The combo moves the layout truth: zoom 150 and a LARGER canvas in the engine's layout view.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus select, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-zoom', verdict: 'proved', effect: 'select value=150 — the layout reports zoom 150 and the sheet canvas grew' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 x');
  await L.tab(page, 'View');
  const before = await L.probe(page, 'layout');
  L.assert(before.zoom === 100, `the probe starts at zoom 100 (${before.zoom})`);
  await L.choose(page, 'cmd-zoom', '150');
  const after = await L.probe(page, 'layout');
  L.assert(after.zoom === 150, `zoom 150 in the layout (${after.zoom})`);
  L.assert(after.pages[0].canvas_px[0] > before.pages[0].canvas_px[0],
    `the canvas grew (${before.pages[0].canvas_px[0]} -> ${after.pages[0].canvas_px[0]})`);
};

if (require.main === module) L.solo(__filename, module.exports);

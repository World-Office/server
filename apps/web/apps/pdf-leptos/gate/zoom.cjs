'use strict';
// PDF-LEPTOS EFFECT PROBE — View > Zoom (the spec's view-zoom-level combo).
// Choosing a value moves the app's REAL viewport transform: zoom 100→150 changes px-per-pt
// from 1.333 to 2.0 and the page canvas from 816×1056 to 1224×1584. Read OUT OF THE
// ENGINE with window.woProbe('layout').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-zoom', verdict: 'proved', effect: 'select value=150 — the layout reports zoom 150, the viewport transform moves 1.333→2.0 px/pt and the canvas is exactly 1224×1584 px' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'View');
  const l0 = await L.layout(page);
  L.assert(l0.zoom === 100, 'the layout starts at zoom 100');
  L.assert(l0.px_per_pt === 1.333, `the transform starts at 1.333 px/pt (${l0.px_per_pt})`);
  L.assert(l0.canvas_px[0] === 816, 'the canvas starts at 816 px wide');
  await L.choose(page, 'cmd-view-zoom-level', '150');
  const l = await L.layout(page);
  L.assert(l.zoom === 150, `zoom 150 in the layout (${l.zoom})`);
  L.assert(l.px_per_pt === 2.0, `the transform moved to 2.0 px/pt (${l.px_per_pt})`);
  L.assert(l.canvas_px[0] === 1224 && l.canvas_px[1] === 1584,
    `the canvas really is 1224×1584 px (${l.canvas_px})`);
};

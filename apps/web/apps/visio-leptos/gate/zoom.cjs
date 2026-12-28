'use strict';
// VISIO-LEPTOS EFFECT PROBE — View > Zoom (combo).
// Choosing a value moves the app's REAL view state: the zoom AND the canvas pixel extent
// the shell paints at. Setup through window.woSetup, the control driven by a REAL
// selectOption, the result read OUT OF THE ENGINE with window.woProbe('layout').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-zoom', verdict: 'proved', effect: 'select value=150 — the layout reports zoom 150 and the page canvas is exactly 1224×1584 px (8.5×11 in at 96 dpi × 1.5)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'View');
  L.assert((await L.layout(page)).zoom === 100, 'the layout starts at zoom 100');
  L.assert((await L.layout(page)).canvas_px[0] === 816, 'the canvas starts at 816 px wide');
  await L.choose(page, 'cmd-zoom-level', '150');
  const l = await L.layout(page);
  L.assert(l.zoom === 150, `zoom 150 in the layout (${l.zoom})`);
  L.assert(l.canvas_px[0] === 1224 && l.canvas_px[1] === 1584,
    `the canvas really is 1224×1584 px (${l.canvas_px})`);
};

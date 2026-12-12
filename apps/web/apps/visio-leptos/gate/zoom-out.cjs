'use strict';
// VISIO-LEPTOS EFFECT PROBE — View > Zoom out.
// One click steps the REAL zoom −25 % and the canvas follows. Setup through
// window.woSetup, the control driven by a REAL bus click, the result read OUT OF THE
// ENGINE with window.woProbe('layout').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-zoom-out', verdict: 'proved', effect: 'one click from 100 — the layout reports zoom 75 and the canvas is exactly 612×792 px' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'View');
  await L.click(page, 'cmd-zoom-out');
  const l = await L.layout(page);
  L.assert(l.zoom === 75, `zoom 75 in the layout (${l.zoom})`);
  L.assert(l.canvas_px[0] === 612 && l.canvas_px[1] === 792,
    `the canvas really is 612×792 px (${l.canvas_px})`);
};

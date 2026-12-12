'use strict';
// VISIO-LEPTOS EFFECT PROBE — View > Zoom in.
// One click steps the REAL zoom +25 % and the canvas follows. Setup through
// window.woSetup, the control driven by a REAL bus click, the result read OUT OF THE
// ENGINE with window.woProbe('layout').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-zoom-in', verdict: 'proved', effect: 'one click from 100 — the layout reports zoom 125 and the canvas is exactly 1020×1320 px' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'View');
  L.assert((await L.layout(page)).zoom === 100, 'the layout starts at zoom 100');
  await L.click(page, 'cmd-zoom-in');
  const l = await L.layout(page);
  L.assert(l.zoom === 125, `zoom 125 in the layout (${l.zoom})`);
  L.assert(l.canvas_px[0] === 1020 && l.canvas_px[1] === 1320,
    `the canvas really is 1020×1320 px (${l.canvas_px})`);
};

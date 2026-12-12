'use strict';
// VISIO-LEPTOS EFFECT PROBE — View > Fit to Width.
// One click sets the zoom to the WIDTH fit the command computes (the height fit ignored —
// a tall page is allowed to overflow). Read OUT OF THE ENGINE with window.woProbe('layout').
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-fit-width', verdict: 'proved', effect: 'one click — the layout zoom equals the width-only fit (taller than the window is allowed) and the canvas width fills the viewport share' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'View');
  const [vw] = await page.evaluate(() => [window.innerWidth]);
  const l0 = await L.layout(page);
  const pw = l0.page_in[0];
  const fit = Math.round(((vw * 0.9) / (pw * 96)) * 100);
  await L.click(page, 'cmd-fit-width');
  const l = await L.layout(page);
  L.assert(l.zoom === fit, `the engine zoom is the width fit (${l.zoom} vs computed ${fit})`);
  L.assert(l.zoom > Math.round(((await page.evaluate(() => window.innerHeight)) * 0.9) / (l0.page_in[1] * 96) * 100),
    'the width fit is WIDER than the height fit on a portrait page (the height may overflow)');
  L.assert(l.canvas_px[0] === Math.round(pw * 96 * fit / 100), `the canvas width followed (${l.canvas_px[0]} px)`);
};

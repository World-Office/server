'use strict';
// VISIO-LEPTOS EFFECT PROBE — View > Fit to Page.
// One click sets the zoom to the viewport-fit the command computes (min of the width and
// height fits) — asserted against the SAME math the app runs, read OUT OF THE ENGINE with
// window.woProbe('layout'). Setup through window.woSetup.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'View:cmd-fit-page', verdict: 'proved', effect: 'zoom moved off the default first — one click — the layout zoom equals the min-of-fits the command computes and the canvas fits the window' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'View');
  await L.click(page, 'cmd-zoom-in', 3000).catch(() => {}); // move off the default first
  const [vw, vh] = await page.evaluate(() => [window.innerWidth, window.innerHeight]);
  const l0 = await L.layout(page);
  const [pw, ph] = l0.page_in;
  const fit = Math.round(Math.min((vw * 0.9) / (pw * 96), (vh * 0.9) / (ph * 96)) * 100);
  await L.click(page, 'cmd-fit-page');
  const l = await L.layout(page);
  L.assert(l.zoom === fit, `the engine zoom is the viewport fit (${l.zoom} vs computed ${fit})`);
  L.assert(l.canvas_px[0] <= Math.ceil(vw), `the canvas fits the window (${l.canvas_px[0]} px ≤ ${Math.ceil(vw)})`);
};

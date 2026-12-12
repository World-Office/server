'use strict';
// PDF-LEPTOS EFFECT PROBE — Annotate > Highlight.
// The toggle arms the tool (the engine's active-tool state), and a REAL page click places
// a Highlight annotation through the app's own click handler. Setup through window.woSetup,
// the control driven by a REAL bus click, the result read OUT OF THE ENGINE with
// window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Annotate:cmd-toggle-highlight', verdict: 'proved', effect: 'toggle arms the highlight tool and a page click places a REAL Highlight annotation in the engine (rect 300,387→412.5,417 pt, quadPoints, the tool color) with its overlay marker' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  L.assert((await L.render(page)).tool === null, 'no tool is active at boot');
  await L.tab(page, 'Annotate');
  await L.click(page, 'cmd-toggle-highlight');
  L.assert((await L.render(page)).tool === 'highlight', `the engine holds the armed tool ("${(await L.render(page)).tool}")`);
  L.assert((await page.getAttribute('#cmd-toggle-highlight', 'aria-pressed')) === 'true', 'the toggle shows pressed');
  // The tool's REAL use: a page click places the annotation (the click handler's path).
  const placed = await L.clickPage(page);
  L.assert((placed || '').includes('addhighlight ok'), `the click placed honestly ("${String(placed).slice(0, 70)}")`);
  const d = await L.doc(page);
  L.assert(d.annotations === 2, `the fixture annot + the placed one (${d.annotations})`);
  const a = await L.annot(page, 1, 1);
  L.assert(a.subtype === 'Highlight', `the engine holds the Highlight annotation (${a.subtype})`);
  L.assert(a.rect[2] - a.rect[0] === 112.5 && a.rect[3] - a.rect[1] === 30,
    `the 112.5×30 pt footprint (${a.rect[2] - a.rect[0]}×${a.rect[3] - a.rect[1]})`);
  // The click lands at pdf pt ~(300, 417); the browser's px→pt mapping carries a
  // sub-pixel rounding, so the anchor is asserted within half a point.
  L.assert(Math.abs(a.rect[0] - 300) < 0.5 && Math.abs(a.rect[3] - 417) < 0.5,
    `anchored at the click, y up (${a.rect[0]}, ${a.rect[3]})`);
  L.assert(a.color === '#ffeb3b', `the tool's color (${a.color})`);
  L.assert(a.author === 'User', `authored by the editor (${a.author})`);
  L.assert(Array.isArray(a.quad_points) && a.quad_points.length === 8, 'the markup quad points travel with it');
  L.assert((await L.markers(page, 'ann-Highlight')) >= 1, 'the overlay paints the marker');
  // A second click of the toggle disarms the tool (clicks select again).
  await L.click(page, 'cmd-toggle-highlight');
  L.assert((await L.render(page)).tool === null, 'the second click disarms the tool');
};

'use strict';
// PDF-LEPTOS EFFECT PROBE — Comment > Text Comment (the spec placement).
// The toggle arms the tool (the engine's active-tool state), and a REAL page click places
// a Text annotation through the app's own click handler. Setup through window.woSetup,
// the control driven by a REAL bus click, the result read OUT OF THE ENGINE with
// window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Annotate:cmd-toggle-textnote', verdict: 'proved', effect: 'toggle arms the text-note tool and a page click places a REAL Text annotation in the engine (empty editable note, tool color no markup quad points)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  L.assert((await L.render(page)).tool === null, 'no tool is active at boot');
  await L.tab(page, 'Comment');
  await L.click(page, 'cmd-text-comment');
  L.assert((await L.render(page)).tool === 'text note', `the engine holds the armed tool ("${(await L.render(page)).tool}")`);
  L.assert((await page.getAttribute('#cmd-text-comment', 'aria-pressed')) === 'true', 'the toggle shows pressed');
  // The tool's REAL use: a page click places the annotation (the click handler's path).
  const placed = await L.clickPage(page);
  L.assert((placed || '').includes('addtext note ok'), `the click placed honestly ("${String(placed).slice(0, 70)}")`);
  const d = await L.doc(page);
  L.assert(d.annotations === 2, `the fixture annot + the placed one (${d.annotations})`);
  const a = await L.annot(page, 1, 1);
  L.assert(a.subtype === 'Text', `the engine holds the Text annotation (${a.subtype})`);
  L.assert(a.rect[2] - a.rect[0] === 112.5 && a.rect[3] - a.rect[1] === 30,
    `the 112.5×30 pt footprint (${a.rect[2] - a.rect[0]}×${a.rect[3] - a.rect[1]})`);
  // The click lands at pdf pt ~(300, 417); the browser's px→pt mapping carries a
  // sub-pixel rounding, so the anchor is asserted within half a point.
  L.assert(Math.abs(a.rect[0] - 300) < 0.5 && Math.abs(a.rect[3] - 417) < 0.5,
    `anchored at the click, y up (${a.rect[0]}, ${a.rect[3]})`);
  L.assert(a.color === '#ff9900', `the tool's color (${a.color})`);
  L.assert(a.author === 'User', `authored by the editor (${a.author})`);
  L.assert(a.contents === '', 'the note starts empty (editable)');
  L.assert(a.quad_points === null, 'a Text annot carries no markup quad points');
  // A second click of the toggle disarms the tool (clicks select again).
  await L.click(page, 'cmd-text-comment');
  L.assert((await L.render(page)).tool === null, 'the second click disarms the tool');
};

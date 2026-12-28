'use strict';
// PDF-LEPTOS EFFECT PROBE — Comment > Free text (the survivor tool).
// The toggle arms the tool (the engine's active-tool state), and a REAL page click places
// a FreeText annotation through the app's own click handler. Setup through window.woSetup,
// the control driven by a REAL bus click, the result read OUT OF THE ENGINE with
// window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Annotate:cmd-toggle-freetext', verdict: 'proved', effect: 'toggle arms the free-text tool and a page click places a REAL FreeText annotation in the engine (empty editable text, black border, tool color)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  L.assert((await L.render(page)).tool === null, 'no tool is active at boot');
  await L.tab(page, 'Comment');
  await L.click(page, 'cmd-toggle-freetext');
  L.assert((await L.render(page)).tool === 'free text', `the engine holds the armed tool ("${(await L.render(page)).tool}")`);
  L.assert((await page.getAttribute('#cmd-toggle-freetext', 'aria-pressed')) === 'true', 'the toggle shows pressed');
  // The tool's REAL use: a page click places the annotation (the click handler's path).
  const placed = await L.clickPage(page);
  L.assert((placed || '').includes('addfree text ok'), `the click placed honestly ("${String(placed).slice(0, 70)}")`);
  const d = await L.doc(page);
  L.assert(d.annotations === 2, `the fixture annot + the placed one (${d.annotations})`);
  const a = await L.annot(page, 1, 1);
  L.assert(a.subtype === 'FreeText', `the engine holds the FreeText annotation (${a.subtype})`);
  L.assert(a.rect[2] - a.rect[0] === 112.5 && a.rect[3] - a.rect[1] === 30,
    `the 112.5×30 pt footprint (${a.rect[2] - a.rect[0]}×${a.rect[3] - a.rect[1]})`);
  // The click lands at pdf pt ~(300, 417); the browser's px→pt mapping carries a
  // sub-pixel rounding, so the anchor is asserted within half a point.
  L.assert(Math.abs(a.rect[0] - 300) < 0.5 && Math.abs(a.rect[3] - 417) < 0.5,
    `anchored at the click, y up (${a.rect[0]}, ${a.rect[3]})`);
  L.assert(a.color === '#4db04f', `the tool's color (${a.color})`);
  L.assert(a.author === 'User', `authored by the editor (${a.author})`);
  L.assert(a.contents === '', 'the text starts empty (editable)');
  L.assert(JSON.stringify(a.border) === JSON.stringify([0, 0, 0]), 'FreeText carries its border');
  // A second click of the toggle disarms the tool (clicks select again).
  await L.click(page, 'cmd-toggle-freetext');
  L.assert((await L.render(page)).tool === null, 'the second click disarms the tool');
};

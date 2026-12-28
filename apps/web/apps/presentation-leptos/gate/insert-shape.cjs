'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Insert > Shape.
// The React palette's filled rect: a text-box shape carrying the palette fill, in the engine.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Insert:cmd-insert-shapes', verdict: 'proved', effect: 'blank slide — one click — the engine holds a textbox shape filled #4f81bd (the palette fill) with real bounds' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Insert');
  await L.click(page, 'cmd-insert-shapes');
  const s = await L.slide(page);
  L.assert(s.shapes_detail.length === 1, `the engine holds 1 shape (${s.shapes_detail.length})`);
  const sh = s.shapes_detail[0];
  L.assert(sh.kind === 'textbox', `the shape is a textbox (${sh.kind})`);
  L.assert(sh.fill === '#4f81bd', `it carries the palette fill (${sh.fill})`);
  L.assert(sh.text === 'Shape', `it carries the default label (${sh.text})`);
  L.assert(sh.h_in > sh.w_in || sh.w_in > 0, `it has real bounds (${sh.w_in}x${sh.h_in} in)`);
};

if (require.main === module) L.solo(__filename, module.exports);

'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Insert > Text Box.
// One click puts a REAL text-box shape in the engine (position, size, text) and selects it.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Insert:cmd-insert-text-box', verdict: 'proved', effect: 'blank slide — one click — the engine holds a textbox shape with the default text, real bounds, and it is selected' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Insert');
  const before = await L.deck(page);
  L.assert(before.slides[0].shapes === 0, `the slide starts empty (${before.slides[0].shapes})`);
  await L.click(page, 'cmd-insert-text-box');
  const s = await L.slide(page);
  L.assert(s.shapes_detail.length === 1, `the engine holds 1 shape (${s.shapes_detail.length})`);
  const sh = s.shapes_detail[0];
  L.assert(sh.kind === 'textbox', `the shape is a textbox (${sh.kind})`);
  L.assert(sh.text === 'Text Box', `it carries the default text (${sh.text})`);
  L.assert(sh.w_in > 0 && sh.h_in > 0, `it has real bounds (${sh.w_in}x${sh.h_in} in)`);
  L.assert(Math.abs(sh.x_in + sh.w_in / 2 - before.slide_size.w_in / 2) < 0.01,
    `it lands on the slide center (${sh.x_in} + ${sh.w_in / 2})`);
  const sel = await L.selection(page);
  L.assert(sel.count === 1 && sel.ids[0] === sh.id, `the new shape is selected (${JSON.stringify(sel.ids)})`);
};

if (require.main === module) L.solo(__filename, module.exports);

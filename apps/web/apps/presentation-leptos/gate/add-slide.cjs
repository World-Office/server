'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Add Slide.
// One click adds a REAL empty slide after the current one and the view follows it.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-add-slide', verdict: 'proved', effect: 'blank deck — one click — the engine holds 2 slides, the new one empty and current, and the deck is undoable' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Home');
  const before = await L.deck(page);
  L.assert(before.slide_count === 1, `the deck starts with 1 slide (${before.slide_count})`);
  await L.click(page, 'cmd-add-slide');
  const d = await L.deck(page);
  L.assert(d.slide_count === 2, `the engine holds 2 slides (${d.slide_count})`);
  L.assert(d.current === 1, `the new slide is the current one (${d.current})`);
  L.assert(d.slides[1].shapes === 0, `the added slide is empty (${d.slides[1].shapes} shapes)`);
  const r = await L.render(page);
  L.assert(r.undo_depth === 1, `the add is undoable (undo depth ${r.undo_depth})`);
  L.assert((await L.rows(page)) === 2, 'the slide list shows a thumbnail for the new slide');
};

if (require.main === module) L.solo(__filename, module.exports);

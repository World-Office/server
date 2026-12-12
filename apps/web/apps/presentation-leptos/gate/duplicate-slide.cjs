'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Duplicate Slide.
// The copy carries the current slide's SHAPES and lands right after it, current.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-duplicate-slide', verdict: 'proved', effect: 'slide 1 (2 shapes) — one click — the engine holds 4 slides, the copy at index 1 with the same 2 shapes and current' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture');
  await L.tab(page, 'Home');
  const before = await L.deck(page);
  L.assert(before.slides[0].shapes === 2, `slide 1 has 2 shapes (${before.slides[0].shapes})`);
  await L.click(page, 'cmd-duplicate-slide');
  const d = await L.deck(page);
  L.assert(d.slide_count === 4, `the engine holds 4 slides (${d.slide_count})`);
  L.assert(d.current === 1, `the copy is the current slide (${d.current})`);
  L.assert(d.slides[1].shapes === 2, `the copy carries the 2 shapes (${d.slides[1].shapes})`);
  L.assert(d.slides[2].shapes === 4, `the old slide 2 follows the copy (${d.slides[2].shapes})`);
  // The copy CLONES shape ids (the app's duplicate semantics), so the shape arm reports the
  // copy's shape 2 while the copy is current — go back and prove the original still exists.
  await L.setup(page, 'slide 1');
  const orig = await L.shape(page, '2');
  L.assert(orig.missing !== true && orig.slide === 0, 'the original shape 2 is still on slide 1');
};

if (require.main === module) L.solo(__filename, module.exports);

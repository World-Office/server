'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Move Slide Up.
// The current slide swaps with its predecessor — the ORDER in the engine changes. Also
// proves the honest refusal on the first slide.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-move-slide-up', verdict: 'proved', effect: 'viewing slide 2 (4 shapes) — one click — the engine order is 4-shape slide first, and slide 1 refuses to move above itself' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture', 'slide 2');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-move-slide-up');
  const d = await L.deck(page);
  L.assert(d.slides[0].shapes === 4, `the 4-shape slide is now first (${d.slides[0].shapes})`);
  L.assert(d.slides[1].shapes === 2, `the old first slide is now second (${d.slides[1].shapes})`);
  L.assert(d.current === 0, `the view follows the moved slide (${d.current})`);

  await L.click(page, 'cmd-move-slide-up', 3000);
  const st = await L.status(page);
  L.assert(/already first|nothing to move/.test(st || ''), `slide 1 refuses to move above itself (${String(st).slice(0, 60)})`);
  const d2 = await L.deck(page);
  L.assert(d2.slides[0].shapes === 4, 'the refused move left the order untouched');
};

if (require.main === module) L.solo(__filename, module.exports);

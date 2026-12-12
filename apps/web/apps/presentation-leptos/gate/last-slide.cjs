'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Last Slide.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-last-slide', verdict: 'proved', effect: '3-slide deck — one click — deck.current is 2 (the last slide) in the engine' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-last-slide');
  const d = await L.deck(page);
  L.assert(d.current === d.slide_count - 1, `deck.current is the last index (${d.current} of ${d.slide_count})`);
  L.assert(d.slides[d.current].current === true, 'the last slide row is marked current');
};

if (require.main === module) L.solo(__filename, module.exports);

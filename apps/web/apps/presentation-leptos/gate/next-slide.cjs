'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Next Slide.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-next-slide', verdict: 'proved', effect: 'viewing slide 1 — one click — deck.current is 1 (slide 2) in the engine' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture');
  await L.tab(page, 'Home');
  const before = await L.deck(page);
  L.assert(before.current === 0, `the deck starts on slide 1 (${before.current})`);
  await L.click(page, 'cmd-next-slide');
  const d = await L.deck(page);
  L.assert(d.current === 1, `deck.current is 1 in the engine (${d.current})`);
};

if (require.main === module) L.solo(__filename, module.exports);

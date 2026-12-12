'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > First Slide.
// Navigation moves the engine's CURRENT slide (and clears the selection, like a user's
// navigation does). Setup goes through window.woSetup, the control is driven by a REAL bus
// click, and the result is read OUT OF THE ENGINE with window.woProbe.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-first-slide', verdict: 'proved', effect: 'viewing slide 3 with a selection — one click — deck.current is 0 and the selection is cleared' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture', 'slide 3', 'select all');
  await L.tab(page, 'Home');
  const before = await L.deck(page);
  L.assert(before.current === 2, `the setup views slide 3 (${before.current})`);
  L.assert((await L.selection(page)).count > 0, 'the setup has a selection');
  await L.click(page, 'cmd-first-slide');
  const d = await L.deck(page);
  L.assert(d.current === 0, `deck.current is 0 in the engine (${d.current})`);
  L.assert((await L.selection(page)).count === 0, 'navigation cleared the selection');
};

if (require.main === module) L.solo(__filename, module.exports);

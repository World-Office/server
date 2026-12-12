'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Clear selection.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-clear-selection', verdict: 'proved', effect: 'shape 2 selected — one click — the engine selection is empty and the deck is untouched' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture', 'select 2');
  await L.tab(page, 'Home');
  L.assert((await L.selection(page)).count === 1, 'the setup selection is live');
  await L.click(page, 'cmd-clear-selection');
  L.assert((await L.selection(page)).count === 0, 'the engine selection is empty');
  const d = await L.deck(page);
  L.assert(d.slide_count === 3 && d.slides[0].shapes === 2, 'the deck itself is untouched');
  const r = await L.render(page);
  L.assert(r.undo_depth === 0, 'a selection change is not a document mutation (no undo entry)');
};

if (require.main === module) L.solo(__filename, module.exports);

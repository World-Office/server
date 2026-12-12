'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Undo.
// Undo walks the REAL history: the added slide disappears from the engine again.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-undo', verdict: 'proved', effect: 'add-slide seed — one undo click — the deck is back to 1 slide in the engine and the seed is redoable' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'add-slide');
  await L.tab(page, 'Home');
  L.assert((await L.deck(page)).slide_count === 2, 'the seed deck has 2 slides');
  await L.click(page, 'cmd-undo');
  const d = await L.deck(page);
  L.assert(d.slide_count === 1, `the added slide is gone again (${d.slide_count} slide(s))`);
  const r = await L.render(page);
  L.assert(r.undo_depth === 0, `history is exhausted (undo depth ${r.undo_depth})`);
  L.assert(r.redo_depth === 1, `the undone state is redoable (redo depth ${r.redo_depth})`);
};

if (require.main === module) L.solo(__filename, module.exports);

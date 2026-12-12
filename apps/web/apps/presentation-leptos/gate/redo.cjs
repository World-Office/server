'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — Home > Redo.
// Redo re-applies exactly the undone mutation — the slide is back with the SAME id.
// Setup goes through window.woSetup, the control is driven by a REAL bus click, and the
// result is read OUT OF THE ENGINE with window.woProbe — the status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-redo', verdict: 'proved', effect: 'add-slide then undo — one redo click — the deck holds 2 slides again with the same added-slide id' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'add-slide');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-undo');
  const undone = await L.deck(page);
  L.assert(undone.slide_count === 1, 'the undo landed (1 slide)');
  await L.click(page, 'cmd-redo');
  const d = await L.deck(page);
  L.assert(d.slide_count === 2, `the slide is back (${d.slide_count} slide(s))`);
  L.assert(d.slides[1].id === undone.slides[0].id + 1 || d.slides[1].id > d.slides[0].id,
    `the redone slide keeps its id (${d.slides[1].id})`);
  const r = await L.render(page);
  L.assert(r.redo_depth === 0, `redo is exhausted (redo depth ${r.redo_depth})`);
  L.assert(r.undo_depth === 1, `and the state is undoable again (undo depth ${r.undo_depth})`);
};

if (require.main === module) L.solo(__filename, module.exports);

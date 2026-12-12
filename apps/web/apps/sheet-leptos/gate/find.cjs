'use strict';
// SHEET-LEPTOS EFFECT PROBE — Edit > Find.
// With no value= the term IS the selection's value; the search MOVES the active cell to the first match in the engine.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-find', verdict: 'proved', effect: 'A1=zz, C9=zz, active C9 — one click — the engine reports A1 active (the first match)' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 zz', 'set C9 zz', 'active C9');
  await L.tab(page, 'Edit');
  const sel = await L.probe(page, 'selected');
  L.assert(sel.active === 'C9', `the probe starts away from the first match (${sel.active})`);
  await L.click(page, 'cmd-find');
  const found = await L.probe(page, 'selected');
  L.assert(found.active === 'A1', `find moved the active cell to the first match (${found.active})`);
};

if (require.main === module) L.solo(__filename, module.exports);

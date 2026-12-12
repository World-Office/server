'use strict';
// SHEET-LEPTOS EFFECT PROBE — Edit > Replace.
// The plain click is the paste-values move: the active FORMULA is frozen to its computed value — the formula is gone from the engine, the number stays.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Edit:cmd-replace', verdict: 'proved', effect: 'A1==1+1 — one click — the engine holds the literal 2, formula null' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 =1+1');
  await L.tab(page, 'Edit');
  const had = await L.cell(page, 'A1');
  L.assert(had.formula === '=1+1', `the setup formula landed (${had.formula})`);
  await L.click(page, 'cmd-replace');
  const c = await L.cell(page, 'A1');
  L.assert(c.formula === null, `the formula is gone from the engine (${c.formula})`);
  L.assert(c.raw === '2', `the frozen value is 2 (${c.raw})`);
};

if (require.main === module) L.solo(__filename, module.exports);

'use strict';
// SHEET-LEPTOS EFFECT PROBE — Home > Bold.
// The clicked toggle lands in the CELL STYLE the engine holds, twice (on, off).
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-bold', verdict: 'proved', effect: 'typed A1, clicked bold twice — cell A1 style.bold flips true then false in the engine' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 score');
  await L.tab(page, 'Home');
  const before = await L.cell(page, 'A1');
  L.assert(!before.style || !before.style.bold, `bold starts off (style.bold=${before.style && before.style.bold})`);
  await L.click(page, 'cmd-bold');
  const on = await L.cell(page, 'A1');
  L.assert(on.style && on.style.bold === true, 'after one click the engine holds style.bold=true');
  await L.click(page, 'cmd-bold');
  const off = await L.cell(page, 'A1');
  L.assert(!off.style || !off.style.bold, 'after the second click style.bold is falsy again (a real toggle)');
};

if (require.main === module) L.solo(__filename, module.exports);

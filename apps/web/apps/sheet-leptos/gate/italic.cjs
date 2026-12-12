'use strict';
// SHEET-LEPTOS EFFECT PROBE — Home > Italic.
// Same toggle contract as bold, for the italic flag.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Home:cmd-italic', verdict: 'proved', effect: 'typed A1, clicked italic twice — cell A1 style.italic flips true then false in the engine' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 note');
  await L.tab(page, 'Home');
  await L.click(page, 'cmd-italic');
  const on = await L.cell(page, 'A1');
  L.assert(on.style && on.style.italic === true, 'after one click the engine holds style.italic=true');
  await L.click(page, 'cmd-italic');
  const off = await L.cell(page, 'A1');
  L.assert(!off.style || !off.style.italic, 'after the second click style.italic is falsy again');
};

if (require.main === module) L.solo(__filename, module.exports);

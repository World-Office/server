'use strict';
// SHEET-LEPTOS EFFECT PROBE — View > Gridlines.
// The checkbox flips the layout truth — gridlines off, then on again.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Layout:cmd-gridlines', verdict: 'proved', effect: 'one click — layout.gridlines false; a second click — true again' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.tab(page, 'Layout');
  L.assert((await L.probe(page, 'layout')).gridlines === true, 'gridlines start shown');
  await L.click(page, 'cmd-gridlines');
  L.assert((await L.probe(page, 'layout')).gridlines === false, 'after one click gridlines are hidden in the layout');
  await L.click(page, 'cmd-gridlines');
  L.assert((await L.probe(page, 'layout')).gridlines === true, 'the second click shows them again');
};

if (require.main === module) L.solo(__filename, module.exports);

'use strict';
// SHEET-LEPTOS EFFECT PROBE — File > New.
// No docserver on the static gate — the click must still produce the REAL local effect: a fresh BLANK workbook in the engine, honestly reported as unsaved.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'File:cmd-new', verdict: 'proved', effect: 'A1=5 — one click — the engine holds a fresh blank workbook (0 cells) and the status says it opened a blank LOCAL workbook' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 5');
  await L.tab(page, 'File');
  const st = await L.click(page, 'cmd-new', 15000);
  const m = await L.probe(page, 'model');
  const cells = m.sheets[0].cells || {};
  L.assert(Object.keys(cells).length === 0, `the engine holds a fresh blank workbook (${Object.keys(cells).length} cells)`);
  L.assert(/blank local workbook/.test(st || ''), `the status names the real, unsaved blank (${String(st).slice(0, 60)})`);
};

if (require.main === module) L.solo(__filename, module.exports);

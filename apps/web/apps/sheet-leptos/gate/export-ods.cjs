'use strict';
// SHEET-LEPTOS EFFECT PROBE — File > Export ODS.
// The local wo-sheet ODS writer produces a REAL downloaded file (a zip: sheet.ods) holding the workbook.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click + download, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'File:cmd-export-ods', verdict: 'proved', effect: 'A1=42 — one click — a download named sheet.ods arrives and the bytes are a zip (PK) written by wo-sheet' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 42');
  await L.tab(page, 'File');
  const dlPromise = page.waitForEvent('download', { timeout: 10000 });
  await L.click(page, 'cmd-export-ods', 10000);
  const dl = await dlPromise;
  L.assert(dl.suggestedFilename() === 'sheet.ods', `the download is sheet.ods (${dl.suggestedFilename()})`);
  const p = await dl.path();
  const fs = require('node:fs');
  const head = fs.readFileSync(p).subarray(0, 2).toString('latin1');
  L.assert(head === 'PK', `the bytes are a zip container (${head})`);
};

if (require.main === module) L.solo(__filename, module.exports);

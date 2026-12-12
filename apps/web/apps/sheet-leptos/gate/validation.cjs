'use strict';
// SHEET-LEPTOS EFFECT PROBE — Data > Data validation.
// The click installs a whole-number rule into the engine over the used block — read from sheet.validations.
// Setup goes through window.woSetup (the app's own op path), the control is driven by a
// REAL bus click, and the result is read OUT OF THE ENGINE with window.woProbe — the
// status line is never the proof.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'Data:cmd-validation', verdict: 'proved', effect: 'A1=Qty, A2=5 — after one click the engine holds a whole-number validation over A1:A2' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'set A1 Qty', 'set A2 5');
  await L.tab(page, 'Data');
  await L.click(page, 'cmd-validation');
  const s = await L.probe(page, 'sheet');
  const v = (s.validations || [])[0];
  L.assert(!!v, 'the engine holds a validation rule');
  L.assert(/whole/i.test(v.type || ''), `the rule is a whole-number rule (${v.type})`);
  L.assert(v.range === 'A1:A2', `the rule covers the used block (${v.range})`);
};

if (require.main === module) L.solo(__filename, module.exports);

// <app> parity sweep — thin shim over the shared per-command sweep.
// gate/sweep.sh (or parity-report.sh) drives it:  node gate/sweep.cjs <served-url>
'use strict';
const path = require('node:path');
const { run } = require('../../parity-common/sweep.cjs');
(async () => {
  const url = process.argv[2];
  if (!url) { console.error('usage: node sweep.cjs <served-url>'); process.exit(2); }
  const rc = await run({
    app: 'presentation-leptos',
    url,
    tabSel: '.bar-tab',
    ctrlSel: '[id^="cmd-"]',
    statusSel: '.statusbar',
    readySubstr: 'ready',
    registerPath: path.join(__dirname, 'register.json'),
    resetSel: '.page',
  });
  process.exit(rc);
})().catch((e) => { console.error('SWEEP runtime error —', e.message); process.exit(2); });

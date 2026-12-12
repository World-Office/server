'use strict';
// PRESENTATION-LEPTOS EFFECT PROBE — File > Download PPTX.
// The engine's own serializer produces a REAL downloaded file (a pptx zip) holding the deck —
// no docserver needed. Setup goes through window.woSetup, the control is driven by a REAL bus
// click + download, and the result is read out of the downloaded BYTES + window.woProbe.
const L = require('./effect-lib.cjs');

module.exports.meta = { key: 'File:cmd-export-pptx', verdict: 'proved', effect: '3-slide deck — one click — presentation.pptx downloads and its bytes are the engine-serialized zip carrying ppt/slides/slide1..3.xml' };
module.exports.probe = async (page, L) => {
  await L.reset(page);
  await L.setup(page, 'fixture');
  const d = await L.deck(page);
  L.assert(d.slide_count === 3, `the deck has 3 slides (${d.slide_count})`);
  await L.tab(page, 'File');
  const dlPromise = page.waitForEvent('download', { timeout: 10000 });
  await L.click(page, 'cmd-export-pptx', 10000);
  const dl = await dlPromise;
  L.assert(dl.suggestedFilename() === 'presentation.pptx', `the download is presentation.pptx (${dl.suggestedFilename()})`);
  const fs = require('node:fs');
  const buf = fs.readFileSync(await dl.path());
  L.assert(buf.subarray(0, 2).toString('latin1') === 'PK', 'the bytes are a zip container (PK)');
  for (const part of ['ppt/slides/slide1.xml', 'ppt/slides/slide2.xml', 'ppt/slides/slide3.xml']) {
    L.assert(buf.includes(part), `the pptx carries ${part} (the deck, byte-faithful)`);
  }
  L.assert(!buf.includes('ppt/slides/slide4.xml'), 'the pptx carries no slide the deck does not have');
};

if (require.main === module) L.solo(__filename, module.exports);

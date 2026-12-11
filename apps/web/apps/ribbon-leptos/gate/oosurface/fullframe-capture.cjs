#!/usr/bin/env node
/* fullframe-capture.cjs — capture the WO editor fullscreen at the OO census viewport (827x1064).
 * Used by gate/oosurface/fullframe.sh so the WO shot has the same geometry as the OO golden. */
const fs = require('fs');
const { chromium } = require('@playwright/test');
const argv = process.argv.slice(2);
const arg = (k, d) => (argv.includes(k) ? argv[argv.indexOf(k) + 1] : d);
const URL = arg('--url', process.env.WO_FULLFRAME_URL || 'http://127.0.0.1:8800/');
const OUT = arg('--out', '/tmp/wo-fullscreen.png');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 827, height: 1064 }, locale: 'de-DE' });
  const errs = [];
  page.on('pageerror', (e) => errs.push(String(e.message).slice(0, 120)));
  await page.goto(URL, { waitUntil: 'networkidle', timeout: 60000 });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 60000 });
  await sleep(4000); // ribbon + document settle
  await page.screenshot({ path: OUT });
  console.log(`fullframe: saved ${OUT} (${errs.length} page errors)`);
  await browser.close();
  if (errs.length) process.exit(2);
})().catch((e) => { console.error('fullframe-capture:', String(e).split('\n')[0]); process.exit(1); });

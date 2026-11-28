// Gate probe for the `?doc=<url>` boot: the app opens the document the URL names (the compare
// demo hands its frame /demo/files/<name>.docx this way) instead of the built-in blank one; a
// failed fetch falls back to the blank document AND says so in the status line; no parameter is
// the old behaviour. Exit code is the gate result; every check asserts something.
const { chromium } = require('@playwright/test');
const fs = require('fs');
const path = require('path');
const url = process.argv[2];

// common.sh serves dist/ and runs the probe from the crate dir, so cwd/dist is the served root.
const fixture = path.join(process.cwd(), 'dist', '_gate-doc.docx');
fs.copyFileSync(path.join(process.cwd(), '../../../../assets/demo.docx'), fixture);

(async () => {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && !m.text().includes('status of 404') && errors.push(m.text()));

  let failed = 0;
  const check = (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} docurl: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };
  // Boot with a query string; `ready` or a loud failure note — never a hang.
  const open = async (query) => {
    await page.goto(url + query, { waitUntil: 'networkidle' });
    await page.waitForFunction(() => /^(ready|doc fetch failed|engine:)/.test(document.querySelector('#status')?.textContent ?? ''), null, { timeout: 20000 });
    return {
      status: await page.textContent('#status'),
      lines: Number(await page.evaluate(() => window.woProbe('lines'))),
      tabs: await page.locator('[role=tab]').count(),
    };
  };

  const blank = await open('');
  check('no parameter opens the blank document', blank.status === 'ready' && blank.lines >= 1, `${blank.status}, ${blank.lines} lines`);

  const doc = await open('?doc=_gate-doc.docx');
  check('?doc opens THAT document (more lines than the blank one)', doc.status === 'ready' && doc.lines >= blank.lines + 5, `${doc.status}, ${doc.lines} lines`);

  const missing = await open('?doc=_missing.docx');
  check('a failed fetch falls back to the blank document and says so',
    /^doc fetch failed — 404/.test(missing.status) && missing.lines === blank.lines && missing.tabs >= 5,
    `${missing.status}, ${missing.lines} lines, ${missing.tabs} tabs`);

  // The 404 itself is EXPECTED (that is the fallback path under test) — the resource-load
  // console error is the browser reporting it, not a page error.
  check('no page errors', errors.length === 0, errors.join(' | '));

  fs.unlinkSync(fixture);
  console.log(failed ? `MODULE: ${failed} FAILED` : 'MODULE OK');
  process.exitCode = failed ? 1 : 0;
  await browser.close();
})().catch((e) => {
  fs.existsSync(fixture) && fs.unlinkSync(fixture);
  console.log(`FAIL docurl: probe crashed — ${e.message}`);
  process.exitCode = 1;
});

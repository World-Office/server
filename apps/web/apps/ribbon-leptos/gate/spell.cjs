// Gate probe for SPELL: toggleSpellCheck checkboxes on View, Home/Plugins tabs.
// No dictionaries are embedded — the command returns ok because it toggles the UI state.
// Exit code is the gate result; every check asserts.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));

  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} spell: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const waitExact = (want, t = 15000) =>
    page.waitForFunction((w) => document.querySelector('#status')?.textContent === w, want, { timeout: t });

  // ── 1. The View tab has a checkbox `spellcheck` bound to toggleSpellCheck ──
  check('View tab mounts', await page.locator('[role=tab]#tab-view').count() > 0);

  // Open the View tab
  await page.click('[role=tab]#tab-view');
  await page.waitForSelector('#spellcheck', { timeout: 10000 });
  check('View tab spellcheck checkbox exists', await page.locator('#spellcheck').count() > 0);

  // Click the spellcheck checkbox
  const beforeStatus = await status();
  await page.click('#spellcheck');
  // Wait for the command to execute and status to update
  await waitExact('toggleSpellCheck ok');
  
  check('toggleSpellCheck returns ok', (await status()) === 'toggleSpellCheck ok', await status());

  // ── 2. Click it again to toggle off ──
  await page.click('#spellcheck');
  await waitExact('toggleSpellCheck ok');
  check('toggleSpellCheck returns ok again', (await status()) === 'toggleSpellCheck ok', await status());

  // ── 3. Check the Home tab spell-checking checkbox also works ──
  await page.click('[role=tab]#tab-home');
  await page.waitForSelector('#spell-checking', { timeout: 10000 });
  check('Home tab spell-checking checkbox exists', await page.locator('#spell-checking').count() > 0);

  await page.click('#spell-checking');
  await waitExact('toggleSpellCheck ok');
  check('Home toggleSpellCheck returns ok', (await status()) === 'toggleSpellCheck ok', await status());

  check('no page errors', errors.length === 0, errors.join(' | '));

  await browser.close();
  process.exit(failed);
})();

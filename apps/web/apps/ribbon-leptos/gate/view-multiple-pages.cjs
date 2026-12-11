// Gate probe for #view-multiple-pages (View > Zoom, command `multiplePages`). The RENDER
// decides: with a two-page document stacked vertically, the control turns the .pages container
// into the multi-page grid — the container's class, the computed grid display, and the pages'

// own boxes moving from stacked (different tops) to side-by-side (same top, different lefts).
// The state is read back out of the live DOM, not from the status string. Exit code is the
// gate result.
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
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 30000 });
  await page.evaluate(() => window.woSetEditMode(true));

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} view-multiple-pages: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const pageBoxes = () =>
    page.evaluate(() =>
      [...document.querySelectorAll('.page')].map((el) => {
        const r = el.getBoundingClientRect();
        return { top: Math.round(r.top), left: Math.round(r.left) };
      }),
    );
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  // ── 1. a two-page document, stacked ───────────────────────────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page').first().click();
  await page.keyboard.type('one');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  await page.click('[role=tab]#tab-insert');
  const pb = await clickStatus('#page-break');
  check('the page-break helper works', pb === 'pageBreak ok', pb);
  await page.locator('.page').nth(1).click();
  await page.keyboard.type('two');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  const n = await page.evaluate(() => document.querySelectorAll('.page').length);
  check('two pages are laid out', n === 2, `pages ${n}`);
  const stacked = await pageBoxes();
  check(
    'the pages start stacked (different tops)',
    stacked.length === 2 && Math.abs(stacked[0].top - stacked[1].top) > 100,
    JSON.stringify(stacked),
  );

  // ── 2. the View tab's control engages the grid ────────────────────────────────────────────
  await page.click('[role=tab]#tab-view');
  const st = await clickStatus('#view-multiple-pages');
  check('the control answers "multiplePages ok (2 columns)"', st === 'multiplePages ok (2 columns)', st);
  check(
    'the .pages container carries the multi class',
    await page.evaluate(() => document.querySelector('.pages')?.classList.contains('multi') ?? false),
  );
  check(
    'the container is a CSS grid now',
    (await page.evaluate(() => getComputedStyle(document.querySelector('.pages')).display)) === 'grid',
  );

  // ── 3. the pages really sit side by side ──────────────────────────────────────────────────
  await page.waitForTimeout(500); // the CSS grid + the zoom re-fit settle
  const sideBySide = await pageBoxes();
  check(
    'both pages share one top (side by side)',
    sideBySide.length === 2 && Math.abs(sideBySide[0].top - sideBySide[1].top) <= 1,
    JSON.stringify(sideBySide),
  );
  check(
    'the pages moved apart horizontally',
    sideBySide[1].left > sideBySide[0].left + 300,
    `lefts ${sideBySide.map((b) => b.left).join(', ')}`,
  );

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL view-multiple-pages: probe crashed — ${e.message}`);
  process.exit(1);
});

// Gate probe for OPS-NAVIGATION: the View > Navigation Pane — the heading list built from the
// layout JSON (`outlineLevel`/`text`), the 220 px column left of the pages, the caret move on
// an entry click, and the honest statuses. Exit code is the gate result; every check asserts.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

const run = async () => {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');

  let failed = 0;
  const check = (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} nav: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };
  const status = () => page.textContent('#status');
  // Click a ribbon control and wait for the status line to answer it.
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };

  // ── 1. a document with two headings: Intro / Top(H1) / Sub(H2) ──
  await page.locator('.page').first().click();
  await page.keyboard.type('Intro');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Top');
  check('heading1 ok', (await clickStatus('#heading1')) === 'heading1 ok');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Sub');
  check('heading2 ok', (await clickStatus('#heading2')) === 'heading2 ok');

  // ── 2. View tab → #navigation: pane shows two heading entries ──
  await page.click('[role=tab]#tab-view');
  const shown = await clickStatus('#navigation');
  check(
    'status shown — 2 headings',
    shown === 'toggleNavigation ok (shown — 2 headings)',
    JSON.stringify(shown)
  );

  const lis = page.locator('#ops-navigation li');
  const n = await lis.count();
  check('2 entries', n === 2, `${n}`);
  const lvl0 = await lis.nth(0).getAttribute('data-level');
  const lvl1 = await lis.nth(1).getAttribute('data-level');
  check('data-level 1 then 2', lvl0 === '1' && lvl1 === '2', `${lvl0},${lvl1}`);
  const t0 = (await lis.nth(0).textContent()) || '';
  const t1 = (await lis.nth(1).textContent()) || '';
  check('texts contain Top / Sub', t0.includes('Top') && t1.includes('Sub'), JSON.stringify([t0, t1]));

  // The pane is a column LEFT of the pages; the pages keep the remaining width.
  const geo = await page.evaluate(() => {
    const pane = document.querySelector('#ops-navigation').getBoundingClientRect();
    const pages = document.querySelector('.pages').getBoundingClientRect();
    return { paneRight: pane.right, pagesLeft: pages.left, pagesRight: pages.right, win: window.innerWidth };
  });
  check('pane left of pages', geo.paneRight <= geo.pagesLeft, `${geo.paneRight} <= ${geo.pagesLeft}`);
  check(
    'pages right edge <= window width',
    geo.pagesRight <= geo.win,
    `${geo.pagesRight} <= ${geo.win}`
  );

  // ── 3. clicking the first entry moves the caret into "Top" ──
  // (Proof: the typed X lands at the end of that paragraph. Ctrl+A selects the WHOLE document —
  // the selection text is "Intro\nTopX\nSub", whose second line must be exactly TopX.)
  await lis.nth(0).click();
  await page.keyboard.type('X');
  await page.keyboard.press('Control+a');
  const sel = await page.evaluate(() => window.woProbe('selected'));
  check(
    'caret moved into Top (typed X there)',
    sel === 'Intro\nTopX\nSub',
    JSON.stringify(sel)
  );

  // ── 4. hide: exact status, pane gone, list cleared ──
  const hidden = await clickStatus('#navigation');
  check('status hidden', hidden === 'toggleNavigation ok (hidden)', JSON.stringify(hidden));
  const paneGone = await page.evaluate(() => {
    const el = document.querySelector('#ops-navigation');
    if (!el) return true;
    const cs = getComputedStyle(el);
    return cs.display === 'none' || el.getBoundingClientRect().width === 0;
  });
  check('pane gone after hide', paneGone === true);
  const lisAfter = await page.locator('#ops-navigation li').count();
  check('list cleared after hide', lisAfter === 0, `${lisAfter}`);
  const navClassGone = await page.evaluate(
    () => !document.querySelector('.app').classList.contains('with-nav')
  );
  check('with-nav removed after hide', navClassGone === true);

  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(failed === 0 ? 'MODULE OK' : `MODULE: ${failed} FAILED`);
  process.exitCode = failed ? 1 : 0;
  await browser.close();
};

run()
  .then(() => process.exit(process.exitCode || 0))
  .catch((e) => {
    console.error(e);
    process.exit(1);
  });

// Gate probe for ribbon/ops find & replace (DD-SEARCH dialog D1, `find` / `replace` —
// Home > Editing). Proves: the dialog opens on #find (title "Find"), typing 'the' counts and
// SELECTS the first match (the engine's select_range — woProbe('selected') === 'the'), the
// count line reads "1 of 2" over "the cat and the hat", Escape closes, the replace dialog
// (title "Find and replace") really replaces, and the term survives reopen. Page errors are
// FAILs. Exit code is the gate result.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

// The measured document text and its truth (host test `find_matches_counts_across_runs`
// pins the same): "the cat and the hat" contains `the` twice.
const DOC = 'the cat and the hat';
const N = 2;

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`);
  };
  const status = () => page.textContent('#status');
  const count = () => page.textContent('#find-count');
  const selected = () => page.evaluate(() => window.woProbe('selected'));
  const overlay = () => page.locator('#dialog-overlay');
  const waitCount = (t) =>
    page.waitForFunction(
      (c) => document.querySelector('#find-count')?.textContent === c,
      t,
      { timeout: 8000 },
    );

  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 30000 });
  await page.click('[role=tab]#tab-home');

  // ── 1. a document with text: click the first line, type ──────────────────────────────────
  await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
  let prev = await status();
  await page.keyboard.type(DOC);
  await page.waitForFunction(
    (p) => document.querySelector('#status')?.textContent !== p,
    prev,
    { timeout: 8000 },
  );

  // ── 2. #find opens the search dialog, titled "Find" ──────────────────────────────────────
  await page.click('#find');
  await overlay().waitFor({ state: 'visible', timeout: 8000 });
  await page.locator('#dialog-search').waitFor({ state: 'visible', timeout: 8000 });
  check(
    'find opens the dialog (role=dialog, aria-modal)',
    (await overlay().count()) === 1 &&
      (await page.locator('#dialog-search').getAttribute('role')) === 'dialog' &&
      (await page.locator('#dialog-search').getAttribute('aria-modal')) === 'true',
  );
  check('title reads "Find"', (await page.textContent('#dialog-title')) === 'Find');
  check('no replace row (find mode)', (await page.locator('#replace-with').count()) === 0);
  check('count starts at 0 of 0', (await count()) === '0 of 0', await count());

  // ── 3. typing 'the' counts AND selects the first match ───────────────────────────────────
  await page.fill('#find-what', 'the');
  await waitCount('1 of 2');
  check(`count line reads "1 of ${N}"`, (await count()) === `1 of ${N}`, await count());
  check(
    `typing 'the' selects the first match`,
    (await selected()) === 'the',
    JSON.stringify(await selected()),
  );
  check(
    'the selection is really shown (a .sel overlay div exists)',
    (await page.locator('.sel').count()) > 0,
  );
  // The typed term went into the INPUT, not the document: select all and read the engine.
  prev = await status();
  await page.keyboard.press('Escape'); // close first — the dialog owns the keyboard
  await overlay().waitFor({ state: 'detached', timeout: 8000 });
  await page.click('#select-all');
  await page.waitForFunction(
    (p) => document.querySelector('#status')?.textContent !== p,
    prev,
    { timeout: 8000 },
  );
  check(
    'the document is byte-identical after counting',
    (await selected()) === DOC,
    JSON.stringify(await selected()),
  );
  check('still exactly one page', (await page.locator('.page').count()) === 1);

  // ── 4. Escape closed the dialog; reopening keeps the term ────────────────────────────────
  check('Escape closed the dialog', (await overlay().count()) === 0);
  await page.click('#find');
  await overlay().waitFor({ state: 'visible', timeout: 8000 });
  check(
    'reopening keeps the previous term',
    (await page.locator('#find-what').inputValue()) === 'the',
  );

  // ── 5. the replace dialog replaces for real ──────────────────────────────────────────────
  await page.keyboard.press('Escape');
  await overlay().waitFor({ state: 'detached', timeout: 8000 });
  await page.click('#replace');
  await overlay().waitFor({ state: 'visible', timeout: 8000 });
  check('title reads "Find and replace"', (await page.textContent('#dialog-title')) === 'Find and replace');
  check('replace row present', (await page.locator('#replace-with').isVisible()) === true);
  check('term kept on the replace side too', (await page.locator('#find-what').inputValue()) === 'the');
  await page.fill('#replace-with', 'da');
  prev = await status();
  await page.click('#replace-once');
  await page.waitForFunction(
    (p) => document.querySelector('#status')?.textContent !== p,
    prev,
    { timeout: 8000 },
  );
  check('status says replace ok (1 replaced)', (await status()) === 'replace ok (1 replaced)', await status());
  const texts = await page.evaluate(() => {
    const m = JSON.parse(window.woProbe('model'));
    return (m.blocks || []).map((b) => (b.runs || []).map((r) => r.text).join(''));
  });
  check(
    'the selected match is really rewritten (the other one untouched)',
    texts[0] === 'da cat and the hat',
    JSON.stringify(texts),
  );
  check(
    'count recomputed after the replace (the second match remains → 1 of 1)',
    (await count()) === '1 of 1',
    await count(),
  );

  // ── 6. Escape closes; nothing left open, no page errors ──────────────────────────────────
  await page.keyboard.press('Escape');
  await overlay().waitFor({ state: 'detached', timeout: 8000 });
  check('Escape closes the replace dialog too', (await overlay().count()) === 0);
  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));

  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL probe crashed — ${e.message}`);
  process.exit(1);
});

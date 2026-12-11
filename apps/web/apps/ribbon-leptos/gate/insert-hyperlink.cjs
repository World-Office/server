// Gate probe for #insert-hyperlink (References > Links, command `link`). The engine decides:
// the References tab's button opens the same modal "Link settings" dialog, a bare caret is
// refused honestly, and the applied link is real twice over — the model run carries the
// hyperlink (woProbe('model')) and the word paints the Hyperlink blue while its neighbour
// stays black (canvas pixels). Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} insert-hyperlink: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const dialogOpen = () => page.evaluate(() => document.querySelector('#dialog-overlay') !== null);
  // Open the dialog from the References tab's control; wait for the window, not a status.
  const openDialog = async () => {
    await page.click('[role=tab]#tab-references');
    await page.click('#insert-hyperlink');
    await page.waitForSelector('#dialog-overlay', { timeout: 8000 });
    await page.waitForSelector('#dialog-link', { timeout: 8000 });
  };
  const submitLink = async (address) => {
    await page.fill('#link-address', address);
    const prev = await status();
    await page.click('#dialog-ok');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };
  // Select "def" in "abc def": the caret to the line start, four right, three with Shift.
  const selectDef = async () => {
    await page.locator('.page').first().click();
    await page.keyboard.press('Home');
    for (let i = 0; i < 4; i++) await page.keyboard.press('ArrowRight');
    for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
  };
  // The first line's ink, split into black and link-blue pixels (A4 at 96 px margins puts the
  // line inside rows 80–130, columns 96–420; blue-over-white keeps b > r, black is grey).
  const ink = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(96, 80, 324, 50).data;
      const black = { n: 0, maxX: -1 };
      const blue = { n: 0, minX: 1e9, maxX: -1 };
      for (let y = 0; y < 50; y++)
        for (let x = 0; x < 324; x++) {
          const i = (y * 324 + x) * 4;
          const [r, g, b] = [d[i], d[i + 1], d[i + 2]];
          const inked = r < 245 || g < 245 || b < 245;
          if (inked && b - r > 4) {
            blue.n++;
            blue.minX = Math.min(blue.minX, x);
            blue.maxX = Math.max(blue.maxX, x);
          } else if (inked) {
            black.n++;
            black.maxX = Math.max(black.maxX, x);
          }
        }
      return { black, blue };
    });

  // ── 1. the document ───────────────────────────────────────────────────────────────────────
  await page.locator('.page').first().click();
  await page.keyboard.type('abc def');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe line', (await status()) === 'insert ok', await status());

  // ── 2. the References tab's control opens the Link dialog ─────────────────────────────────
  await openDialog();
  check('the Link settings dialog opens', (await page.textContent('#dialog-title')) === 'Link settings' && (await dialogOpen()));
  await page.keyboard.press('Escape');
  await page.waitForSelector('#dialog-overlay', { state: 'detached', timeout: 8000 });
  check('Escape closes it again', !(await dialogOpen()));

  // ── 3. a bare caret is refused, honestly, and the dialog stays for the fix ────────────────
  await selectDef();
  await page.keyboard.press('Home');
  await openDialog();
  const sr = await submitLink('https://example.com');
  check('a bare caret is refused', sr === 'link failed — select the text to link first', sr);
  check('the dialog stays open after the refusal', await dialogOpen());
  await page.keyboard.press('Escape');
  await page.waitForSelector('#dialog-overlay', { state: 'detached', timeout: 8000 });

  // ── 4. the link lands in the engine and paints ────────────────────────────────────────────
  await selectDef();
  check('the selection is "def"', (await probe('selected')) === 'def', await probe('selected'));
  await openDialog();
  check('the Display prefills with the selected text fragment', (await page.inputValue('#link-display')) === 'def');
  const st = await submitLink('  https://example.com  ');
  check('the link lands with an exact status', st === 'link ok (linked "def" → https://example.com)', st);
  check('the dialog closed', !(await dialogOpen()));
  const m = JSON.parse(await probe('model'));
  const runs = (m.blocks || []).flatMap((b) => b.runs || []);
  check(
    'the model run carries the hyperlink (w:hyperlink r:id)',
    runs.some((r) => r.text === 'def' && r.hyperlink_rid),
    JSON.stringify(runs.map((r) => [r.text, r.hyperlink_rid ?? null])),
  );
  const k = await ink();
  check('"abc " is still black', k.black.n > 20, `black px ${k.black.n}`);
  check('"def" is link blue', k.blue.n > 20, `blue px ${k.blue.n}`);
  check('only "def" turned blue', k.blue.minX > k.black.maxX, `blue x≥${k.blue.minX}, black x≤${k.black.maxX}`);

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL insert-hyperlink: probe crashed — ${e.message}`);
  process.exit(1);
});

// Gate probe for #insert-header-footer (Insert > Header & Footer, command `editHeader`). The
// engine decides: the control opens the header editor for its input, the typed header lands in
// `body.header` (HeaderFooter{blocks} — woProbe('model')), the body stays untouched, and the
// RENDER proves the region in pixels: the header band above the content box gains ink while
// the body's first line never moves. Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} insert-header-footer: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-headers')).display !== 'none');
  const mode = () => page.evaluate(() => document.querySelector('#ops-headers').dataset.mode);
  const submit = async (text) => {
    await page.fill('#headers-value', text);
    const prev = await status();
    await page.press('#headers-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };
  // The header band is everything above the content box (A4 at 96 px margins → rows 0..96);
  // the body's ink is measured inside the content box only, so the furniture can never be
  // mistaken for it.
  const ink = ([x0, y0, x1, y1]) =>
    page.evaluate(([x0, y0, x1, y1]) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(x0, y0, x1 - x0, y1 - y0).data;
      let n = 0;
      for (let k = 0; k < d.length; k += 4) if (d[k] < 128 && d[k + 1] < 128) n++;
      return n;
    }, [x0, y0, x1, y1]);
  // The topmost dark-ink row inside the content box — where the body's first line starts.
  const topInk = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const W = 793, M = 96, H = 1123;
      const d = c.getContext('2d').getImageData(M, M, W - 2 * M, H - M).data;
      const w = W - 2 * M;
      for (let row = 0; row < H - M; row++)
        for (let col = 0; col < w; col++) {
          const i = (row * w + col) * 4;
          if (d[i] < 128 && d[i + 1] < 128) return M + row;
        }
      return -1;
    });

  // ── 1. the document ───────────────────────────────────────────────────────────────────────
  await page.locator('.page').first().click();
  await page.keyboard.type('body line');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the body line', (await status()) === 'insert ok', await status());
  const HDR = [0, 0, 793, 96];
  check('the header band is blank before any header', (await ink(HDR)) === 0, String(await ink(HDR)));
  const bodyTop = await topInk();

  // ── 2. the Insert tab's control opens the header editor ───────────────────────────────────
  await page.click('[role=tab]#tab-insert');
  const prev = await status();
  await page.click('#insert-header-footer');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
  const st = await status();
  check('the control answers "editHeader ok (type the header text)"', st === 'editHeader ok (type the header text)', st);
  check('the editor is open in its header mode', (await shown()) && (await mode()) === 'header', `${await shown()} mode=${await mode()}`);

  // ── 3. a blank header text is refused, honestly, and the panel stays for the fix ──────────
  const sr = await submit('   ');
  check('a blank header text is refused', sr === 'editHeader failed — type the header text', sr);
  check('the editor stays open after the refusal', await shown());

  // ── 4. the header lands in the engine ─────────────────────────────────────────────────────
  const st2 = await submit('Confidential draft');
  check('the header lands with an exact status', st2 === 'editHeader ok (header "Confidential draft")', st2);
  const m = JSON.parse(await probe('model'));
  check(
    'the header is in the model (HeaderFooter{blocks})',
    m.header?.blocks?.length === 1 && m.header.blocks[0].runs[0].text === 'Confidential draft',
    JSON.stringify(m.header),
  );
  check('the body is untouched', !JSON.stringify(m.blocks).includes('Confidential') && JSON.stringify(m.blocks).includes('body line'));

  // ── 5. the region really paints, and the body never moves ─────────────────────────────────
  check('the header paints in the band above the content box', (await ink(HDR)) > 0, String(await ink(HDR)));
  check('the body\'s first line never moved', (await topInk()) === bodyTop, `${bodyTop} → ${await topInk()}`);

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL insert-header-footer: probe crashed — ${e.message}`);
  process.exit(1);
});

// Format Painter gate (ops/clipboard.rs `copyStyle`): the button arms with the CARET run's
// formatting; the next drag-selection paints exactly the keys the source really had onto that
// range, through the real engine. Word positions come from canvas PIXELS (dark-column groups,
// the largest gap is the word space) — the engine's layout JSON is not exposed to the gate.
// Exit code is the gate result; page errors are FAILs.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

let failed = 0;
const check = (name, ok, detail = '') => {
  if (!ok) failed++;
  console.log(`${ok ? 'PASS' : 'FAIL'} format-painter: ${name}${detail ? ' — ' + detail : ''}`);
};

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', undefined, { timeout: 30000 });
  await page.evaluate(() => window.woSetEditMode(true));
  await page.click('[role=tab]#tab-home');

  const status = () => page.textContent('#status');
  const waitExact = (want, t = 15000) =>
    page.waitForFunction((w) => document.querySelector('#status')?.textContent === w, want, { timeout: t });
  const waitStart = (prefix, t = 15000) =>
    page.waitForFunction((p) => document.querySelector('#status')?.textContent?.startsWith(p), prefix, { timeout: t });
  const selected = () => page.evaluate(() => window.woProbe('selected'));
  const runfmt = () => page.evaluate(() => JSON.parse(window.woProbe('runfmt')));
  const bodyHasClass = () => page.evaluate(() => document.body.classList.contains('format-painter'));
  const pageCursor = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('.page')).cursor);
  const ink = () => page.evaluate(() => Number(window.woProbe('dark')));

  // Canvas-px → viewport-px (the pages are centred in a scroll container).
  const box = await page.locator('.page canvas').boundingBox();
  const vx = (x) => box.x + x;
  const vy = (y) => box.y + y;

  try {
    // ── 1. seed: click the page, type "abc def". ──
    await page.locator('.page canvas').click({ position: { x: 120, y: 120 } });
    await page.keyboard.type('abc def');
    await waitExact('insert ok');
    check('typed "abc def" (insert ok)', (await status()) === 'insert ok', await status());

    // ── 2. word geometry from canvas pixels: dark columns, the largest gap is the space. ──
    const geo = await page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      const W = c.width;
      const H = c.height;
      const dark = [];
      let minY = H;
      let maxY = -1;
      for (let x = 0; x < W; x++) {
        let n = 0;
        for (let y = 0; y < H; y++) {
          const i = (y * W + x) * 4;
          if (d[i] < 128 && d[i + 1] < 128 && d[i + 2] < 128) {
            n++;
            if (y < minY) minY = y;
            if (y > maxY) maxY = y;
          }
        }
        if (n > 0) dark.push(x);
      }
      if (dark.length === 0) return null;
      let split = 0;
      let best = 0;
      for (let i = 1; i < dark.length; i++) {
        const g = dark[i] - dark[i - 1];
        if (g > best) { best = g; split = i; }
      }
      return {
        abc: { x0: dark[0], x1: dark[split - 1] },
        def: { x0: dark[split], x1: dark[dark.length - 1] },
        y: Math.round((minY + maxY) / 2),
        gap: best,
      };
    });
    check('word geometry measured (two groups split by the space)', !!geo && geo.gap >= 3,
      geo ? `gap=${geo.gap}px abc=[${geo.abc.x0},${geo.abc.x1}] def=[${geo.def.x0},${geo.def.x1}] y=${geo.y}` : 'no ink');

    // ── 3. drag-select "abc" (mousedown at 'a', mouseup just past 'c'). The engine lays the
    //        line out at the page's left edge (a base quirk: indent only, no content_x), so
    //        every x below is measured ink geometry — never an assumed margin. The engine's
    //        click→char mapping snaps to the NEAREST char boundary, so the mouseup goes just
    //        past 'c' (abc.x1 + 1): inside the LEFT half of the space. (Aim it at "def.x0 − 2"
    //        and, since the margin fix put the line at content_x, that is past the space's
    //        midpoint and the selection honestly reads "abc ".) ──
    const dragTo = async (x0, x1) => {
      const a = Math.max(x0, 1); // stay on the canvas: the line begins at x≈1
      await page.mouse.move(vx(a), vy(geo.y));
      await page.mouse.down();
      await page.mouse.move(vx((a + x1) / 2), vy(geo.y), { steps: 5 });
      await page.mouse.move(vx(x1), vy(geo.y), { steps: 5 });
    };
    await dragTo(geo.abc.x0, geo.abc.x1 + 1);
    await page.mouse.up();
    check('drag-select "abc"', (await selected()) === 'abc', JSON.stringify(await selected()));

    // ── 4. Ctrl+B on the selection: bold. ──
    const inkBefore = await ink();
    await page.keyboard.press('Control+b');
    await waitExact('key b ok');
    check('bold re-rasterized the page (ink grew)', (await ink()) > inkBefore,
      `dark ${inkBefore} → ${await ink()}`);
    // The caret after Ctrl+B sits on the selection's END edge — in the non-bold ` def` run
    // (runs split at the edges now, as in Word). The bold is read inside "abc".
    await page.mouse.click(vx(Math.round((geo.abc.x0 + geo.abc.x1) / 2)), vy(geo.y));
    check('selection is gone after the click', (await selected()) === '', JSON.stringify(await selected()));
    const fmtBold = await runfmt();
    check('Ctrl+B bolded "abc" (engine runfmt inside "abc")', fmtBold.bold === true, JSON.stringify(fmtBold));

    // ── 5. the caret inside the bold "abc": the painter copies the caret run's formatting. ──
    //        (A caret at the end of "def" would copy NON-bold — Word's painter too.) ──

    // ── 6. #copy-style with NO selection: copy the caret run's formatting and ARM. ──
    await page.click('#copy-style');
    await waitStart('copyStyle ok (armed: bold');
    const armedStatus = await status();
    check('armed status names what was copied', armedStatus.startsWith('copyStyle ok (armed: bold'), armedStatus);
    check('body carries the format-painter class while armed', (await bodyHasClass()) === true);
    check('the armed page shows the crosshair', (await pageCursor()) === 'crosshair', await pageCursor());

    // ── 7. armed + drag-select "def" + mouseup: the painter paints through the engine.
    //        Down lands on 'd' (def.x0 + 2 — measured), up past the line's end clamps to the
    //        last char; the selection is asserted BEFORE the mouseup that paints. ──
    await dragTo(geo.def.x0 + 2, geo.def.x1 + 3);
    check('drag-select "def" while armed', (await selected()) === 'def', JSON.stringify(await selected()));
    await page.mouse.up();
    await waitStart('copyStyle ok (painted: bold');
    const paintedStatus = await status();
    check('painted status', paintedStatus.startsWith('copyStyle ok (painted: bold'), paintedStatus);
    check('the paint disarmed the painter (body class dropped)', (await bodyHasClass()) === false);
    check('the crosshair is gone after the paint', (await pageCursor()) === 'text', await pageCursor());

    // ── 8. engine truth: "def" is bold now, and "abc" is STILL bold. ──
    await page.mouse.click(vx(geo.def.x1 + 2), vy(geo.y));
    const fmtDef = await runfmt();
    check('the painted run is bold (engine runfmt at "def")', fmtDef.bold === true, JSON.stringify(fmtDef));
    await page.mouse.click(vx(Math.round((geo.abc.x0 + geo.abc.x1) / 2)), vy(geo.y));
    const fmtAbc = await runfmt();
    check('"abc" is still bold (engine runfmt at "abc")', fmtAbc.bold === true, JSON.stringify(fmtAbc));

    // ── 9. re-arm, then a mouseup WITHOUT a selection keeps it armed (Word's behaviour). ──
    await page.click('#copy-style');
    await waitStart('copyStyle ok (armed:');
    const reArmed = await status();
    check('re-arm works', reArmed.startsWith('copyStyle ok (armed: bold'), reArmed);
    await page.mouse.click(vx(geo.def.x1 + 3), vy(geo.y)); // a click, not a drag
    await page.waitForTimeout(400);
    const afterBare = await status();
    // The painter must still be ARMED (body class kept) and must NOT have painted; the
    // editor's own click feedback ("click ok") is the normal mousedown path and stays.
    check('a mouseup without a selection keeps it armed',
      (await bodyHasClass()) === true && !afterBare.includes('painted') && afterBare !== 'copyStyle ok (disarmed)',
      `status=${afterBare} class=${await bodyHasClass()}`);

    // ── 10. clicking the button again DISARMS. ──
    await page.click('#copy-style');
    await waitExact('copyStyle ok (disarmed)');
    check('second click disarms', (await status()) === 'copyStyle ok (disarmed)', await status());
    check('disarm drops the body class', (await bodyHasClass()) === false);

    check('no page errors', errors.length === 0, errors.join(' | '));
  } catch (e) {
    check('runtime error', false, e.message);
  } finally {
    await browser.close();
    console.log(failed === 0 ? '\nMODULE OK' : `\nMODULE: ${failed} FAILED`);
    process.exitCode = failed ? 1 : 0;
  }
})().catch((e) => {
  console.error('PROBE CRASHED', e && e.message ? e.message : e);
  process.exit(1);
});

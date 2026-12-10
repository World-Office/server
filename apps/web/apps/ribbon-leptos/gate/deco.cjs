// Gate probe for PARA-DECO: Home > Paragraph > Shading and Borders (ops/para_deco.rs on the
// engine's paragraph keys). What is DRAWN decides: the fill behind the paragraph's whole content
// box, the lines around it, and their removal. Exit code is the gate result; every check asserts.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

// A4 at 72 pt margin: the content box in page px (margin 96, width ≈ 601).
const CONTENT_LEFT = 96;
const CONTENT_RIGHT = CONTENT_LEFT + 601;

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
  const check = (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} deco: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-para-deco')).display);
  const mode = () =>
    page.evaluate(() => document.querySelector('#ops-para-deco').dataset.mode);
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  const pick = async (sel, want) => {
    const s = await clickStatus(sel);
    check(`${want} status is exact`, s === want, s);
  };

  // The page raster's top 320 rows, summarised per row: dark glyph/line px and yellow px,
  // plus the right-most dark px inside the text band. Page px == canvas px at 100 % zoom.
  const scan = () =>
    page.evaluate(({ left, right }) => {
      const c = document.querySelector('.page canvas');
      const rows = Math.min(c.height, 320);
      const d = c.getContext('2d').getImageData(0, 0, c.width, rows).data;
      const px = (x, y) => {
        const i = (y * c.width + x) * 4;
        return [d[i], d[i + 1], d[i + 2]];
      };
      const out = { width: c.width, dark: [], yellow: [] };
      for (let y = 0; y < rows; y++) {
        let dk = 0;
        let ye = 0;
        for (let x = 0; x < c.width; x++) {
          const [r, g, b] = px(x, y);
          if (r < 100 && g < 100 && b < 100) dk++;
          if (r > 200 && g > 200 && b < 80) ye++;
        }
        out.dark.push(dk);
        out.yellow.push(ye);
      }
      // The text band: rows with glyph ink (some dark px, far less than a line's worth).
      const inkRows = out.dark.map((n, y) => (n > 0 && n < 400 ? y : -1)).filter((y) => y >= 0);
      out.band = inkRows.length ? { top: inkRows[0], bottom: inkRows[inkRows.length - 1] } : null;
      let last = -1;
      if (out.band) {
        for (let y = out.band.top; y <= out.band.bottom; y++) {
          for (let x = 0; x < c.width; x++) {
            const [r, g, b] = px(x, y);
            if (r < 100 && g < 100 && b < 100 && x > last) last = x;
          }
        }
      }
      out.inkRight = last;
      out.left = left;
      out.right = right;
      return out;
    }, { left: CONTENT_LEFT, right: CONTENT_RIGHT });

  // Pixel truth: colours are re-read live.
  const pixel = (x, y) =>
    page.evaluate(({ x, y }) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(x, y, 1, 1).data;
      return [d[0], d[1], d[2]];
    }, { x, y });
  const isDark = ([r, g, b]) => r < 100 && g < 100 && b < 100;
  const isYellow = ([r, g, b]) => r > 200 && g > 200 && b < 80;
  const isWhite = ([r, g, b]) => r > 240 && g > 240 && b > 240;
  const borderRows = (s) => s.dark.map((n, y) => (n >= 400 ? y : -1)).filter((y) => y >= 0);
  const yellowIn = (x0, x1, y0, y1) =>
    page.evaluate(({ x0, x1, y0, y1 }) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(x0, y0, x1 - x0, y1 - y0).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i] > 200 && d[i + 1] > 200 && d[i + 2] < 80) n++;
      return n;
    }, { x0, x1, y0, y1 });

  // ── 0. A typed paragraph, nothing decorated yet
  await page.locator('.page').first().click();
  await page.keyboard.type('abc def');
  await page.waitForFunction(() => document.querySelector('#status').textContent === 'insert ok');
  const s0 = await scan();
  check('text band found', !!s0.band && s0.band.bottom > s0.band.top, JSON.stringify(s0.band));
  check('ink right edge found inside the content box', s0.inkRight > CONTENT_LEFT + 20 && s0.inkRight < CONTENT_LEFT + 200, String(s0.inkRight));
  check('no fill before', s0.yellow.every((n) => n === 0), `max yellow/row ${Math.max(...s0.yellow)}`);
  check('no lines before', borderRows(s0).length === 0, JSON.stringify(borderRows(s0)));
  const band = s0.band;
  const midY = Math.round((band.top + band.bottom) / 2);
  const sample = [s0.inkRight + 10, s0.inkRight + 70, band.top, band.bottom + 1];

  // ── 1. Shading: the button opens the swatches; yellow fills the paragraph's content box
  const opened = await clickStatus('#shading');
  check('shading button opens the panel', opened === 'shading ok (pick a color)', opened);
  check('panel is shown in shading mode', (await shown()) === 'block' && (await mode()) === 'shading', `${await shown()} ${await mode()}`);
  check('nine choices (8 swatches + No Color)', (await page.locator('#ops-para-deco [data-fill]').count()) === 9);
  // `closest()` answers Ok(None) for "not inside" — the closer used to test `is_err()`.
  // #status is pointer-events:none (index.html) — the status BAR is the real outside surface.
  await page.click('#statusbar');
  check('a click outside closes the panel', (await shown()) === 'none', await shown());
  // (A re-open repeats the status, so wait for the panel, not a status change.)
  await page.click('#shading');
  await page.waitForSelector('#ops-para-deco.open');
  await pick('#ops-para-deco [data-fill="FFFF00"]', 'shading ok (#ffff00)');
  check('panel closed after the pick', (await shown()) === 'none', await shown());
  const ye = await yellowIn(...sample);
  check('yellow right of the text (> 300 px)', ye > 300, String(ye));
  check('yellow at the far right of the content box', isYellow(await pixel(CONTENT_RIGHT - 20, midY)), JSON.stringify(await pixel(CONTENT_RIGHT - 20, midY)));
  check('white above the box (left of the content edge)', isWhite(await pixel(CONTENT_LEFT - 5, midY)), JSON.stringify(await pixel(CONTENT_LEFT - 5, midY)));
  check('white right of the content box', isWhite(await pixel(CONTENT_RIGHT + 5, midY)), JSON.stringify(await pixel(CONTENT_RIGHT + 5, midY)));

  // ── 2. Borders: Box draws the four sides of the content box, over the shading
  const openedB = await clickStatus('#borders');
  check('borders button opens the panel', openedB === 'borders ok (pick a preset)', openedB);
  check('panel is shown in borders mode', (await shown()) === 'block' && (await mode()) === 'borders', `${await shown()} ${await mode()}`);
  check('four presets', (await page.locator('#ops-para-deco [data-preset]').count()) === 4);
  await pick('#ops-para-deco [data-preset="box"]', 'borders ok (box)');
  check('panel closed after the pick', (await shown()) === 'none', await shown());
  const s2 = await scan();
  const lines = borderRows(s2);
  check('a line above the text', lines.some((y) => y <= band.top && y >= band.top - 12), JSON.stringify({ lines, band }));
  check('a line below the text', lines.some((y) => y >= band.bottom && y <= band.bottom + 12), JSON.stringify({ lines, band }));
  const top = lines.find((y) => y <= band.top);
  // (No top line → FAIL without probing a NaN coordinate.)
  const ends = top === undefined ? null : [await pixel(CONTENT_LEFT + 14, top), await pixel(CONTENT_RIGHT - 17, top)];
  check('the top line spans the content box', ends !== null && ends.every(isDark), JSON.stringify(ends));
  const sides = [await pixel(CONTENT_LEFT, midY), await pixel(CONTENT_RIGHT - 1, midY)];
  check('left and right sides of the box', sides.every(isDark), JSON.stringify(sides));
  check('shading still behind the text', (await yellowIn(...sample)) > 300);
  // ── 3. All and Grid draw the same box (no "between" bar in the model): exactly two lines
  for (const preset of ['all', 'grid']) {
    await clickStatus('#borders');
    await pick(`#ops-para-deco [data-preset="${preset}"]`, `borders ok (${preset})`);
    const n = borderRows(await scan()).length;
    check(`${preset} draws exactly two horizontal lines`, n === 2, String(n));
  }

  // ── 4. No Color removes the fill and leaves the lines
  await clickStatus('#shading');
  await pick('#ops-para-deco [data-fill="none"]', 'shading ok (none)');
  const yeNone = await yellowIn(...sample);
  check('no fill after No Color', yeNone === 0, String(yeNone));
  check('lines still there after No Color', borderRows(await scan()).length === 2);

  // ── 5. None removes the lines
  await clickStatus('#borders');
  await pick('#ops-para-deco [data-preset="none"]', 'borders ok (none)');
  const s5 = await scan();
  check('no lines after None', borderRows(s5).length === 0, JSON.stringify(borderRows(s5)));
  check('text is intact', !!s5.band && s5.band.bottom > s5.band.top, JSON.stringify(s5.band));

  // ── 6. Typing still works after the picks (focus came back to the editor)
  const before = await status();
  await page.keyboard.type(' ghi');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
  check('typing works after the picks', (await status()) === 'insert ok', await status());

  // ── 7. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL deco: probe crashed — ${e.message.split('\n')[0]}`);
  process.exit(2);
});

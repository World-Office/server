// Gate probe for MARKS: Home > Paragraph > Show/Hide ¶ (ops/marks.rs on the engine's
// set_show_marks). What is DRAWN decides: a grey "·" in the space between two words, a grey "¶"
// after each paragraph's last char, the ink untouched, and both gone when hidden again.
// Exit code is the gate result; every check asserts something.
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
  const check = (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} marks: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };

  // The page raster's top 320 rows, grouped into text bands (runs of rows with ink): per band,
  // per column, the dark-ink px count and the neutral-grey px count (r≈g≈b within 8, 120<v<180
  // — the mark grey is #9A9A9A; anti-aliased glyph edges are grey too, so only a DELTA proves
  // a mark). Page px == canvas px at 100 % zoom.
  const scan = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const rows = Math.min(c.height, 320);
      const d = c.getContext('2d').getImageData(0, 0, c.width, rows).data;
      const rowDark = new Array(rows).fill(0);
      for (let i = 0; i < d.length; i += 4) {
        if (d[i] < 100 && d[i + 1] < 100 && d[i + 2] < 100) rowDark[(i / 4 / c.width) | 0]++;
      }
      const bands = [];
      let cur = null;
      for (let y = 0; y < rows; y++) {
        if (rowDark[y] > 0) {
          if (!cur) cur = { top: y, bottom: y, dark: new Array(c.width).fill(0), grey: new Array(c.width).fill(0) };
          cur.bottom = y;
          for (let x = 0; x < c.width; x++) {
            const i = (y * c.width + x) * 4;
            const [r, g, b] = [d[i], d[i + 1], d[i + 2]];
            if (r < 100 && g < 100 && b < 100) cur.dark[x]++;
            else if (Math.abs(r - g) <= 8 && Math.abs(g - b) <= 8 && r > 120 && r < 180) cur.grey[x]++;
          }
        } else if (cur && y - cur.bottom >= 3) {
          bands.push(cur);
          cur = null;
        }
      }
      if (cur) bands.push(cur);
      return { width: c.width, bands };
    });

  // A band's ink extent and the first ≥3-column ink-free run inside it (the space).
  const words = (b) => {
    const ink = b.dark.map((n, x) => (n > 0 ? x : -1)).filter((x) => x >= 0);
    const first = ink[0];
    const last = ink[ink.length - 1];
    let gap = null;
    let run = 0;
    for (let x = first; x <= last; x++) {
      if (b.dark[x] > 0) {
        if (run >= 3 && !gap) gap = [x - run, x - 1];
        run = 0;
      } else run++;
    }
    return { first, last, gap };
  };
  const greySum = (b, x0, x1) => b.grey.slice(Math.max(0, x0), x1 + 1).reduce((a, v) => a + v, 0);
  const darkSum = (b) => b.dark.reduce((a, v) => a + v, 0);
  const sameRows = (a, b) => a.length === b.length && a.every((x, i) => x.top === b[i].top && x.bottom === b[i].bottom);
  // Nothing to probe → a clean FAIL and exit, never a crash on a missing band.
  const needRaster = (s, why) => {
    if (s.bands.length >= 2 && words(s.bands[0]).gap) return;
    check(why, false, JSON.stringify(s.bands.map((b) => [b.top, b.bottom])));
    console.log(`MODULE FAILED ${failed} CHECKS`);
    browser.close();
    process.exit(1);
  };

  // ── 0. Two paragraphs: "ab cd" ⏎ "ef" — nothing grey yet beyond the glyphs' own edges
  await page.locator('.page').first().click();
  await page.keyboard.type('ab cd');
  await page.keyboard.press('Enter');
  await page.keyboard.type('ef');
  await page.waitForFunction(() => document.querySelector('#status').textContent === 'insert ok');
  const s0 = await scan();
  check('two text bands', s0.bands.length === 2, JSON.stringify(s0.bands.map((b) => [b.top, b.bottom])));
  const w0 = s0.bands.map(words);
  check('a space found in the first paragraph', !!w0[0].gap, JSON.stringify(w0[0]));
  const paraEnd = (w) => [w.last + 2, w.last + 16];

  // ── 1. Shown: a "·" in the space, a "¶" after each paragraph's last char, the ink untouched
  const shown = await clickStatus('#nonprinting');
  check('shown status is exact', shown === 'toggleNonprinting ok (shown)', shown);
  const s1 = await scan();
  needRaster(s1, 'the raster still has two bands with a space');
  check('the bands did not move', sameRows(s0.bands, s1.bands), JSON.stringify(s1.bands.map((b) => [b.top, b.bottom])));
  const w1 = s1.bands.map(words);
  const dot = greySum(s1.bands[0], w1[0].gap[0], w1[0].gap[1]) - greySum(s0.bands[0], w0[0].gap[0], w0[0].gap[1]);
  check('grey in the space (> 4 px)', dot > 4, String(dot));
  check('the space is still free of ink', s1.bands[0].dark.slice(w1[0].gap[0], w1[0].gap[1] + 1).every((n) => n === 0));
  for (const i of [0, 1]) {
    const [a, z] = paraEnd(w1[i]);
    const pilcrow = greySum(s1.bands[i], a, z) - greySum(s0.bands[i], a, z);
    check(`grey ¶ right of paragraph ${i + 1}'s last char (> 4 px)`, pilcrow > 4, String(pilcrow));
  }
  check('ink unchanged (dark px per band identical)', s0.bands.every((b, i) => darkSum(b) === darkSum(s1.bands[i])), `${s0.bands.map(darkSum)} vs ${s1.bands.map(darkSum)}`);

  // ── 2. Hidden again: exactly the raster from before
  const hidden = await clickStatus('#nonprinting');
  check('hidden status is exact', hidden === 'toggleNonprinting ok (hidden)', hidden);
  const s2 = await scan();
  needRaster(s2, 'the raster still has two bands with a space after hiding');
  check('the bands did not move', sameRows(s0.bands, s2.bands), JSON.stringify(s2.bands.map((b) => [b.top, b.bottom])));
  const w2 = s2.bands.map(words);
  check('no grey left in the space', greySum(s2.bands[0], w2[0].gap[0], w2[0].gap[1]) === greySum(s0.bands[0], w0[0].gap[0], w0[0].gap[1]), `${greySum(s2.bands[0], w2[0].gap[0], w2[0].gap[1])} vs ${greySum(s0.bands[0], w0[0].gap[0], w0[0].gap[1])}`);
  for (const i of [0, 1]) {
    const [a, z] = paraEnd(w2[i]);
    check(`no grey ¶ left after paragraph ${i + 1}`, greySum(s2.bands[i], a, z) === greySum(s0.bands[i], a, z));
  }
  check('ink unchanged again', s0.bands.every((b, i) => darkSum(b) === darkSum(s2.bands[i])));

  // ── 3. Typing still works after the toggles (focus came back to the editor)
  const before = await status();
  await page.keyboard.type('g');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
  check('typing works after the toggles', (await status()) === 'insert ok', await status());

  // ── 4. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL marks: probe crashed — ${e.message.split('\n')[0]}`);
  process.exit(2);
});

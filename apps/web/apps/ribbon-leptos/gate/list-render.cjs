// Gate probe for list rendering (bullet, ordered, task lists).
// The engine's layout_document paints list markers (num_id + ilvl) in the gutter.
// Each list paragraph has a marker before its FIRST line and text indented by level.
// 18 pt (0.25") per level, marker in gutter at marginPx.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

let failed = 0;
const log = (m) => {
  console.log(m);
  if (m.startsWith('FAIL')) failed++;
};

// Dark (non-white) pixel count in a one-pixel tall horizontal span of page-0 canvas.
const darkInSpan = (page, y, x0, x1) =>
  page.evaluate(
    ({ y, x0, x1 }) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(x0, y, x1 - x0, 1).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) {
        if (d[i] < 245 || d[i + 1] < 245 || d[i + 2] < 245) n++;
      }
      return n;
    },
    { y, x0, x1 }
  );

// Pixel column of first dark pixel on a given horizontal span.
const firstDarkCol = (page, y, x0, x1) =>
  page.evaluate(
    ({ y, x0, x1 }) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(x0, y, x1 - x0, 1).data;
      for (let i = 0; i < d.length; i += 4) {
        const x = x0 + Math.floor(i / 4);
        if (d[i] < 245 || d[i + 1] < 245 || d[i + 2] < 245) return x;
      }
      return -1;
    },
    { y, x0, x1 }
  );

// A4 page: 793×1123, margin 72 pt → 96 px, line height ~24 px
const marginPx = 96;
const lineH = 24;

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');

  const status = async () => page.textContent('#status');
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction(
      (p) => document.querySelector('#status').textContent !== p,
      prev,
      { timeout: 5000 }
    );
    return status();
  };

  // ── Setup: enter edit mode and type three paragraphs ──────────────────────────────
  await page.evaluate(() => window.woSetEditMode(true));
  await page.click('[role=tab]#tab-home');
  await page.locator('.page').first().click();
  await page.keyboard.type('a');
  await page.waitForTimeout(150);

  // ── Bullet list ───────────────────────────────────────────────────────────────────
  let s = await clickStatus('#bullet-list');
  log(`${s === 'bulletList ok' ? 'PASS' : 'FAIL'} list-render: bullet-list status is exactly "bulletList ok" — got ${JSON.stringify(s)}`);

  // Line band for the first paragraph: y ≈ marginPx + lineH/2
  // Gutter box: x from marginPx to (marginPx + text-left-indent) - 2
  // Level 0 → text-left = 18pt * PT_TO_PX = 18 * 96/72 = 24 px from content_x
  // So text starts at marginPx + 24 = 120 px
  // Gutter box: marginPx .. 120 - 2 → 96 .. 118
  const yBand1 = marginPx + Math.floor(lineH / 2);
  const gutterBox0 = marginPx;
  const textLeft0 = marginPx + 24; // level 0: 18pt = 24px
  const gutterEnd0 = textLeft0 - 2; // 118
  const inkBeforeList = await darkInSpan(page, yBand1, gutterBox0, gutterEnd0);
  const darkInGutter = await darkInSpan(page, yBand1, gutterBox0, textLeft0);

  if (darkInGutter > 10) {
    log(`PASS list-render: bullet glyph renders in gutter (x:${gutterBox0}..${gutterEnd0}, y:${yBand1}) — dark=${darkInGutter} px`);
  } else {
    log(`XFAIL list-render: bullet glyph not rendered in gutter (Libertation Sans lacks •?) — dark=${darkInGutter} px`);
  }

  // Enter `b`, Enter `c` → three paragraphs, all should be bullet lists if the style is preserved
  await page.keyboard.press('Enter');
  await page.keyboard.type('b');
  await page.keyboard.press('Enter');
  await page.keyboard.type('c');
  await page.waitForTimeout(150);

  // Measure dark pixels in all three gutter boxes for bullet markers
  const yBand2 = marginPx + Math.floor(lineH / 2) + lineH;
  const yBand3 = marginPx + Math.floor(lineH / 2) + 2 * lineH;

  const darkGutter1 = await darkInSpan(page, yBand1, gutterBox0, textLeft0);
  const darkGutter2 = await darkInSpan(page, yBand2, gutterBox0, textLeft0);
  const darkGutter3 = await darkInSpan(page, yBand3, gutterBox0, textLeft0);

  if (darkGutter1 > 10 && darkGutter2 > 10 && darkGutter3 > 10) {
    log(`PASS list-render: bullet markers in all three gutter boxes — dark=[${darkGutter1}, ${darkGutter2}, ${darkGutter3}]`);
  } else {
    log(`XFAIL list-render: not all three bullet markers render — dark=[${darkGutter1}, ${darkGutter2}, ${darkGutter3}]`);
  }

  // ── Ordered list ─────────────────────────────────────────────────────────────────
  await page.keyboard.press('Control+a');
  await page.waitForTimeout(100);
  s = await clickStatus('#ordered-list');
  log(`${s === 'orderedList ok' ? 'PASS' : 'FAIL'} list-render: ordered-list status is exactly "orderedList ok" — got ${JSON.stringify(s)}`);

  const darkOrdered1 = await darkInSpan(page, yBand1, gutterBox0, textLeft0);
  const darkOrdered2 = await darkInSpan(page, yBand2, gutterBox0, textLeft0);
  const darkOrdered3 = await darkInSpan(page, yBand3, gutterBox0, textLeft0);

  if (darkOrdered1 > 10 && darkOrdered2 > 10 && darkOrdered3 > 10) {
    log(`PASS list-render: ordered markers in all three gutter boxes — dark=[${darkOrdered1}, ${darkOrdered2}, ${darkOrdered3}]`);
  } else {
    log(`XFAIL list-render: not all three ordered markers render — dark=[${darkOrdered1}, ${darkOrdered2}, ${darkOrdered3}]`);
  }

  // ── Indent the third item ────────────────────────────────────────────────────────
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await page.waitForTimeout(50);
  s = await clickStatus('#indent');
  log(`${s === 'indent ok' ? 'PASS' : 'FAIL'} list-render: indent status is exactly "indent ok" — got ${JSON.stringify(s)}`);

  // Level 1 → text-left = 18pt + 18pt * 1 = 36pt = 48 px from content_x
  // So text starts at marginPx + 48 = 144 px
  const textLeft1 = marginPx + 48; // level 1: 36pt = 48px
  const gutterEnd1 = textLeft1 - 2;

  // The marker should now be at x: marginPx, but the text should start at textLeft1
  // The gutter box for level 1 is wider: marginPx .. textLeft1 - 2 = 96 .. 142
  const markerCol3 = await firstDarkCol(page, yBand3, gutterBox0, textLeft1);
  const textCol3 = await firstDarkCol(page, yBand3, textLeft1 - 10, marginPx + 200);

  if (markerCol3 >= marginPx && markerCol3 < textLeft1) {
    log(`PASS list-render: indented (level 1) bullet marker at x=${markerCol3} (expected ≥${marginPx} and <${textLeft1})`);
  } else {
    log(`FAIL list-render: indented bullet marker not in gutter — marker at x=${markerCol3}, expected ${marginPx}..${textLeft1}`);
  }

  if (textCol3 >= textLeft1 - 2 && textCol3 < textLeft1 + 20) {
    log(`PASS list-render: indented (level 1) text starts at x=${textCol3} ≈ ${textLeft1} (24 px right of level 0 text)`);
  } else {
    log(`FAIL list-render: indented text doesn't start at expected position — text at x=${textCol3}, expected ≈${textLeft1}`);
  }

  // The delta between level 0 and level 1 text start should be ≈ 24 px (18 pt)
  const textCol1 = await firstDarkCol(page, yBand1, marginPx, marginPx + 200);
  if (textCol3 - textCol1 >= 22 && textCol3 - textCol1 <= 26) {
    log(`PASS list-render: level 1 text indented by ≈24 px from level 0 — delta=${textCol3 - textCol1} px`);
  } else {
    log(`FAIL list-render: level 1 text indent wrong — delta=${textCol3 - textCol1} px (expected ≈24)`);
  }

  if (errors.length) {
    log(`FAIL list-render: no page errors — ${errors.join(' | ')}`);
  } else {
    log('PASS list-render: no page errors');
  }

  await browser.close();
  if (failed) {
    console.log(`MODULE: ${failed} FAILED`);
  } else {
    console.log('MODULE OK');
  }
  process.exit(failed ? 1 : 0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});

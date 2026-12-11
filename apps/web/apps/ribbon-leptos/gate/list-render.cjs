// Gate probe for list rendering (bullet, ordered, task lists).
// The engine's layout_document paints list markers (num_id + ilvl) in the gutter.
// Each list paragraph has a marker before its FIRST line and text indented by level.
// 18 pt (0.25") per level, marker in gutter at the page margin (content_x).
//
// Geometry (A4, 72 pt margin → 96 px): level 0 text at 96 + 24 = 120 px, marker at 96;
// level 1 text at 96 + 48 = 144 px, marker at 120. The line pitch is NOT assumed — list
// lines are found as ink clusters in the gutter.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

let failed = 0;
const log = (m) => {
  console.log(m);
  if (m.startsWith('FAIL')) failed++;
};

// Pixel truth over a BOX, never one row: a bullet's ink is a 5 px dot a few rows ABOVE the
// line's vertical middle, and the line pitch is 12 pt × 1.15 = 18.4 px, not 24. Ink is any
// channel < 245 on the page-0 canvas.
const inkAt = (d, i) => d[i] < 245 || d[i + 1] < 245 || d[i + 2] < 245;
const boxData = `({ x0, y0, x1, y1 }) => {
  const d = document.querySelector('.page canvas').getContext('2d')
    .getImageData(x0, y0, x1 - x0, y1 - y0).data;
  return { d, w: x1 - x0, h: y1 - y0, x0, y0 };
}`;

// Dark pixel count in a box.
const darkInBox = (page, x0, y0, x1, y1) =>
  page.evaluate(
    new Function(
      'a',
      `const { d } = (${boxData})(a); let n = 0;
       for (let i = 0; i < d.length; i += 4) if (${inkAt}(d, i)) n++; return n;`
    ),
    { x0, y0, x1, y1 }
  );

// Groups of consecutive rows that hold ink anywhere in x0..x1 → [{ y0, y1 }] (y1 exclusive).
const inkRowClusters = (page, x0, y0, x1, y1) =>
  page.evaluate(
    new Function(
      'a',
      `const { d, w, h, y0 } = (${boxData})(a); const out = []; let start = -1;
       for (let y = 0; y < h; y++) {
         let inky = false;
         for (let x = 0; x < w && !inky; x++) inky = (${inkAt})(d, (y * w + x) * 4);
         if (inky && start < 0) start = y;
         if (!inky && start >= 0) { out.push({ y0: y0 + start, y1: y0 + y }); start = -1; }
       }
       if (start >= 0) out.push({ y0: y0 + start, y1: y0 + h });
       return out;`
    ),
    { x0, y0, x1, y1 }
  );

// Leftmost column with ink anywhere in rows y0..y1, or -1.
const firstDarkCol = (page, x0, y0, x1, y1) =>
  page.evaluate(
    new Function(
      'a',
      `const { d, w, h, x0 } = (${boxData})(a);
       for (let x = 0; x < w; x++) for (let y = 0; y < h; y++) {
         if ((${inkAt})(d, (y * w + x) * 4)) return x0 + x;
       }
       return -1;`
    ),
    { x0, y0, x1, y1 }
  );

// A4 page: 793×1123, margin 72 pt → 96 px.
const marginPx = 96;
const textLeft0 = marginPx + 24; // level 0: 18 pt = 24 px
const textLeft1 = marginPx + 48; // level 1: 36 pt = 48 px
const scanBottom = marginPx + 3 * 24; // three lines at any pitch ≤ 24 px

// The marker rows and the text's first ink column for every list line in the gutter.
const listLines = async (page) => {
  const clusters = await inkRowClusters(page, marginPx, marginPx, textLeft0 - 2, scanBottom);
  return Promise.all(
    clusters.map(async (c) => ({
      ...c,
      ink: await darkInBox(page, marginPx, c.y0, textLeft0 - 2, c.y1),
      textX: await firstDarkCol(page, textLeft0 - 2, c.y0 - 2, marginPx + 200, c.y1 + 4),
    }))
  );
};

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

  const one = await listLines(page);
  log(
    one.length === 1 && one[0].ink > 10
      ? `PASS list-render: bullet marker renders in the gutter (x:${marginPx}..${textLeft0 - 2}, y:${one[0]?.y0}..${one[0]?.y1}) — dark=${one[0]?.ink} px`
      : `FAIL list-render: bullet marker not rendered in the gutter — lines=${JSON.stringify(one)}`
  );
  log(
    one.length === 1 && one[0].textX >= textLeft0 - 2 && one[0].textX < textLeft0 + 8
      ? `PASS list-render: level 0 text starts right of the gutter — x=${one[0]?.textX} ≈ ${textLeft0}`
      : `FAIL list-render: level 0 text does not start at the list indent — lines=${JSON.stringify(one)}`
  );

  // Enter `b`, Enter `c` → three paragraphs; the list style is carried by Enter.
  await page.keyboard.press('Enter');
  await page.keyboard.type('b');
  await page.keyboard.press('Enter');
  await page.keyboard.type('c');
  await page.waitForTimeout(150);

  const bullets = await listLines(page);
  const describe = (ls) => JSON.stringify(ls.map((l) => [l.y0, l.ink, l.textX]));
  log(
    bullets.length === 3 && bullets.every((l) => l.ink > 10)
      ? `PASS list-render: bullet markers on all three lines — [y, dark, textX] ${describe(bullets)}`
      : `FAIL list-render: not all three bullet markers render — [y, dark, textX] ${describe(bullets)}`
  );
  log(
    bullets.length === 3 && bullets.every((l) => l.textX >= textLeft0 - 2 && l.textX < textLeft0 + 8)
      ? `PASS list-render: all three bullet texts start at the level 0 indent (x ≈ ${textLeft0}) — ${describe(bullets)}`
      : `FAIL list-render: bullet texts do not all start at the level 0 indent — ${describe(bullets)}`
  );

  // ── Ordered list ─────────────────────────────────────────────────────────────────
  await page.keyboard.press('Control+a');
  await page.waitForTimeout(100);
  s = await clickStatus('#ordered-list');
  log(`${s === 'orderedList ok' ? 'PASS' : 'FAIL'} list-render: ordered-list status is exactly "orderedList ok" — got ${JSON.stringify(s)}`);

  const ordered = await listLines(page);
  log(
    ordered.length === 3 && ordered.every((l) => l.ink > 10)
      ? `PASS list-render: ordered markers on all three lines — [y, dark, textX] ${describe(ordered)}`
      : `FAIL list-render: not all three ordered markers render — [y, dark, textX] ${describe(ordered)}`
  );
  // A number glyph is ~11 rows tall; the bullet dot is 5. Same ink count on a line would
  // mean the selection-wide apply missed it and the bullet is still there.
  const rows = (ls) => ls.map((l) => `${l.y0}..${l.y1}`).join(', ');
  log(
    ordered.length === 3 && ordered.every((l) => l.y1 - l.y0 >= 9)
      ? `PASS list-render: ordered markers are numbers, not bullets — glyph rows ${rows(ordered)}`
      : `FAIL list-render: ordered markers are not number glyphs (bullets left behind?) — glyph rows ${rows(ordered)}`
  );

  // ── Indent the third item ────────────────────────────────────────────────────────
  // The caret is on line 1 (Home) or line 3 (after the ranged apply); two ArrowDowns land on
  // line 3 either way.
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await page.waitForTimeout(50);
  s = await clickStatus('#indent');
  log(`${s === 'indent ok' ? 'PASS' : 'FAIL'} list-render: indent status is exactly "indent ok" — got ${JSON.stringify(s)}`);

  const level1 = ordered.length === 3 ? ordered[2] : { y0: marginPx + 40, y1: marginPx + 60 };
  const band3 = { y0: level1.y0 - 2, y1: level1.y1 + 4 };
  const markerCol3 = await firstDarkCol(page, marginPx, band3.y0, textLeft1, band3.y1);
  const textCol3 = await firstDarkCol(page, textLeft1 - 2, band3.y0, marginPx + 200, band3.y1);
  const textCol1 = await firstDarkCol(page, textLeft0 - 2, ordered[0]?.y0 ?? marginPx, marginPx + 200, (ordered[0]?.y1 ?? marginPx + 12) + 4);

  log(
    markerCol3 >= marginPx + 22 && markerCol3 < textLeft1
      ? `PASS list-render: level 1 marker moved right by one level — x=${markerCol3} (expected ≈${marginPx + 24}, < ${textLeft1})`
      : `FAIL list-render: level 1 marker not at the level 1 gutter position — marker at x=${markerCol3}, expected ${marginPx + 22}..${textLeft1}`
  );
  log(
    textCol3 >= textLeft1 - 2 && textCol3 < textLeft1 + 12
      ? `PASS list-render: level 1 text starts at x=${textCol3} ≈ ${textLeft1}`
      : `FAIL list-render: level 1 text doesn't start at the level 1 indent — text at x=${textCol3}, expected ≈${textLeft1}`
  );
  log(
    textCol3 - textCol1 >= 22 && textCol3 - textCol1 <= 26
      ? `PASS list-render: level 1 text indented by ≈24 px from level 0 — delta=${textCol3 - textCol1} px`
      : `FAIL list-render: level 1 text indent wrong — delta=${textCol3 - textCol1} px (expected ≈24)`
  );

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

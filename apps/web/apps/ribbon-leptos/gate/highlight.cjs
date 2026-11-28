const { chromium } = require('@playwright/test');

// HIGHLIGHT gate — the text highlight (Home > Text Highlight Color) is PAINTED behind the
// glyphs, not only stored. Pixel truth: the band of the live first line (the `.sel` overlay
// IS the engine's selection_rects: x/y/w/h of the laid-out line) must show yellow fill AND
// still show dark glyph ink on top; Word's "No Color" (highlight "none") must clear it.
// A FAIL line fails the gate; a PASS without an assertion is forbidden.
let failed = 0;

async function run() {
  const url = process.argv[2];
  const browser = await chromium.launch();
  const context = await browser.newContext({
    viewport: { width: 1600, height: 1000 },
  });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => {
    if (m.type() === 'error') errors.push(m.text());
  });

  const log = (msg) => {
    if (msg.startsWith('FAIL')) failed++;
    console.log(msg);
  };

  try {
    await page.goto(url, { waitUntil: 'networkidle' });
    await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');

    await page.evaluate(() => window.woSetEditMode(true));
    await page.click('[role=tab]#tab-home');
    await page.locator('.page').first().click();
    await page.keyboard.type('hello');
    await page.waitForFunction(() => document.querySelector('#status').textContent === 'insert ok');

    // Select all: the `.sel` overlay is the engine's selection rects — the line band
    // (x = line.x .. +width, y = line.y .. +height). A ranged apply collapses the selection,
    // so the band is captured BEFORE the swatch and reused for every measurement.
    await page.keyboard.press('Control+A');
    await page.waitForSelector('.sel');
    const band = await page.evaluate(() => {
      const sel = document.querySelector('.sel').getBoundingClientRect();
      const cv = document.querySelector('.page canvas').getBoundingClientRect();
      return {
        x: Math.max(0, Math.round(sel.left - cv.left)),
        y: Math.max(0, Math.round(sel.top - cv.top)),
        w: Math.max(1, Math.round(sel.width)),
        h: Math.max(1, Math.round(sel.height)),
      };
    });
    // The first line sits inside the top margin (72 pt = 96 px down); its box is one line tall
    // and as wide as the typed word. (x is the line's left edge in canvas coords — 0 at the
    // content edge.)
    if (band.h >= 8 && band.h <= 60 && band.w > 10 && band.y >= 90 && band.y <= 220 && band.x >= 0) {
      log(`PASS band geometry — ${JSON.stringify(band)}`);
    } else {
      log(`FAIL band geometry — ${JSON.stringify(band)}`);
    }

    const countInBand = () =>
      page.evaluate(({ x, y, w, h }) => {
        const c = document.querySelector('.page canvas');
        const d = c.getContext('2d').getImageData(x, y, w, h).data;
        let yellow = 0;
        let ink = 0;
        for (let i = 0; i < d.length; i += 4) {
          if (d[i] > 200 && d[i + 1] > 200 && d[i + 2] < 80) yellow++;
          if (d[i] < 100 && d[i + 1] < 100 && d[i + 2] < 100) ink++;
        }
        return { yellow, ink };
      }, band);

    const before = await countInBand();
    if (before.yellow === 0) {
      log(`PASS band has no fill before — yellow: ${before.yellow}`);
    } else {
      log(`FAIL band has no fill before — yellow: ${before.yellow}`);
    }

    // The swatch selector (gate/font.cjs's panel): open the picker, pick yellow.
    await page.click('#highlight-color');
    await page.waitForSelector('#ops-font.open[data-color="highlight"]');
    await page.click('button[title="#ffff00"]');
    await page.waitForFunction(
      () => document.querySelector('#status').textContent === 'highlight ok (#ffff00)',
    );
    const st = await page.textContent('#status');
    if (st === 'highlight ok (#ffff00)') {
      log(`PASS highlight status — ${st}`);
    } else {
      log(`FAIL highlight status — got ${st}`);
    }

    // The refresh's canvas repaint is scheduled — poll, then judge pixels.
    let after = before;
    for (let i = 0; i < 20; i++) {
      await page.waitForTimeout(100);
      after = await countInBand();
      if (after.yellow > 200 && after.ink > 20) break;
    }
    if (after.yellow > 200) {
      log(`PASS highlight painted behind the glyph — yellow: ${after.yellow} (> 200)`);
    } else {
      log(`FAIL highlight painted behind the glyph — yellow: ${after.yellow}`);
    }
    if (after.ink > 20) {
      log(`PASS glyph ink still on top — ink: ${after.ink} (> 20)`);
    } else {
      log(`FAIL glyph ink still on top — ink: ${after.ink}`);
    }

    // "No Color" (the panel's none swatch → highlight "none", w:highlight val="none").
    await page.keyboard.press('Control+A'); // the yellow apply collapsed the selection
    await page.click('#highlight-color');
    await page.waitForSelector('#ops-font.open[data-color="highlight"]');
    await page.click('#ops-font button[title="none"]');
    await page.waitForFunction(
      () => document.querySelector('#status').textContent === 'highlight ok (none)',
    );
    const st2 = await page.textContent('#status');
    if (st2 === 'highlight ok (none)') {
      log(`PASS none status — ${st2}`);
    } else {
      log(`FAIL none status — got ${st2}`);
    }
    let cleared = after;
    for (let i = 0; i < 20; i++) {
      await page.waitForTimeout(100);
      cleared = await countInBand();
      if (cleared.yellow === 0) break;
    }
    if (cleared.yellow === 0) {
      log('PASS none clears the fill — yellow: 0');
    } else {
      log(`FAIL none clears the fill — yellow: ${cleared.yellow}`);
    }
  } catch (e) {
    log(`FAIL runtime error — ${e.message}`);
  } finally {
    await browser.close();
  }
  for (const e of errors) log(`FAIL page error — ${e}`);

  console.log(failed === 0 ? 'MODULE OK' : `MODULE: ${failed} FAILED`);
  process.exitCode = failed ? 1 : 0;
}

run()
  .then(() => process.exit(process.exitCode || 0))
  .catch((e) => {
    console.error(e);
    process.exit(1);
  });

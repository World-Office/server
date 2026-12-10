const { chromium } = require('@playwright/test');

// A FAIL line must fail the gate (see `log`): this probe used to log FAILs and still exit 0,
// which is how a dead Home > Font group stayed "green". XFAIL lines do not count.
let failed = 0;

async function run() {
  const url = process.argv[2];
  const browser = await chromium.launch();
  const context = await browser.newContext({
    viewport: { width: 1600, height: 1000 },
  });
  const page = await context.newPage();

  const log = (msg) => {
    if (msg.startsWith('FAIL')) failed++;
    console.log(msg);
  };

  try {
    await page.goto(url, { waitUntil: 'networkidle' });
    await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');

    // 1. Basic setup
    await page.evaluate(() => window.woSetEditMode(true));
    await page.click('[role=tab]#tab-home');
    await page.locator('.page').first().click();
    await page.keyboard.type('sample text');
    await page.waitForFunction(() => document.querySelector('#status').textContent === 'insert ok');
    
    // Select 'sample text'
    await page.keyboard.press('Control+A');
    const selected = await page.evaluate(() => window.woProbe('selected'));
    if (selected === 'sample text') {
      log('PASS selected text');
    } else {
      log(`FAIL selected text — got ${selected}`);
    }

    // 2. Font Size
    await page.selectOption('#font-size', '20pt');
    await page.waitForFunction(() => document.querySelector('#status').textContent === 'font-size ok (20 pt)');
    const sizeStatus = await page.textContent('#status');
    if (sizeStatus === 'font-size ok (20 pt)') {
      log('PASS font-size status');
    } else {
      log(`FAIL font-size status — got ${sizeStatus}`);
    }
    const fmt = await page.evaluate(() => JSON.parse(window.woProbe('runfmt')));
    if (fmt.fontSize === 40) {
      log('PASS font-size engine (40 half-pt)');
    } else {
      log(`FAIL font-size engine — got ${fmt.fontSize}`);
    }

    // 3. Font Family. The ranged size apply cleared the selection (editor convention) and left
    // the caret on the empty "next char" run; re-select the text so the family lands on it.
    await page.keyboard.press('Control+A');
    await page.selectOption('#font-family', 'Aptos');
    await page.waitForFunction(() => document.querySelector('#status').textContent === 'font-family ok (Aptos — no embedded face, rendered with the fallback)');
    const familyStatus = await page.textContent('#status');
    if (familyStatus === 'font-family ok (Aptos — no embedded face, rendered with the fallback)') {
      log('PASS font-family status');
    } else {
      log(`FAIL font-family status — got ${familyStatus}`);
    }
    const fmt2 = await page.evaluate(() => JSON.parse(window.woProbe('runfmt')));
    if (fmt2.fontName === 'Aptos') {
      log('PASS font-family engine');
    } else {
      log(`FAIL font-family engine — got ${fmt2.fontName}`);
    }

    // 4. Text Color — same re-select, then open the panel (the button carries the bar colour as
    // value but only OPENS; the swatch applies).
    await page.keyboard.press('Control+A');
    // `woProbe('dark')` is a plain dark-pixel COUNT (same contract as clipboard.cjs).
    const darkBefore = await page.evaluate(() => Number(window.woProbe('dark')));
    await page.click('#text-color');
    await page.waitForSelector('#ops-font.open');
    // `closest()` answers Ok(None) for "not inside" — the closer used to test `is_err()`.
    // #status is pointer-events:none (index.html) — the status BAR is the real outside surface.
    await page.click('#statusbar');
    const outsideClosed = (await page.isVisible('#ops-font.open')) === false;
    log(`${outsideClosed ? 'PASS' : 'FAIL'} click outside closes the panel`);
    await page.click('#text-color');
    await page.waitForSelector('#ops-font.open');
    await page.click('button[title="#ff0000"]');
    await page.waitForFunction(() => document.querySelector('#status').textContent === 'text-color ok (#ff0000)');
    const colorStatus = await page.textContent('#status');
    if (colorStatus === 'text-color ok (#ff0000)') {
      log('PASS text-color status');
    } else {
      log(`FAIL text-color status — got ${colorStatus}`);
    }

    const darkAfter = await page.evaluate(() => Number(window.woProbe('dark')));
    const redPixels = await page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let count = 0;
      for (let i = 0; i < d.length; i += 4) {
        if (d[i] > 180 && d[i+1] < 90 && d[i+2] < 90) count++;
      }
      return count;
    });
    if (redPixels > 0 && darkAfter < darkBefore) {
      log(`PASS text-color pixels — red: ${redPixels}, dark: ${darkAfter} < ${darkBefore}`);
    } else {
      log(`FAIL text-color pixels — red: ${redPixels}, dark: ${darkAfter} vs ${darkBefore}`);
    }

    // 5. Highlight Color — same re-select (the red ranged apply collapsed the selection), then
    // open the panel (the button carries the bar colour as value but only OPENS; the swatch
    // applies). The engine paints the fill behind the glyphs (wo-renderer-wasm layout.rs), so
    // the status is the EXACT ok and the yellow count must be real (this used to be the
    // XFAIL "stored, not rendered yet").
    await page.keyboard.press('Control+A');
    await page.click('#highlight-color');
    await page.waitForSelector('#ops-font.open[data-color="highlight"]');
    await page.click('button[title="#ffff00"]');
    await page.waitForFunction((prev) => {
      const s = document.querySelector('#status').textContent;
      return s && s.startsWith('highlight ok (#ffff00');
    }, 'text-color ok (#ff0000)');
    const highStatus = await page.textContent('#status');

    if (highStatus === 'highlight ok (#ffff00)') {
      log(`PASS highlight status — ${highStatus}`);
    } else {
      log(`FAIL highlight status — got ${highStatus}`);
    }

    // The refresh schedules the canvas repaint — poll a little, then judge the pixels.
    let yellowPixels = 0;
    for (let i = 0; i < 20 && yellowPixels === 0; i++) {
      await page.waitForTimeout(100);
      yellowPixels = await page.evaluate(() => {
        const c = document.querySelector('.page canvas');
        const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
        let count = 0;
        for (let i = 0; i < d.length; i += 4) {
          if (d[i] > 200 && d[i+1] > 200 && d[i+2] < 110) count++;
        }
        return count;
      });
    }

    if (yellowPixels > 0) {
      log(`PASS highlight rendering — ${yellowPixels} yellow pixels`);
    } else {
      log(`FAIL highlight rendering — 0 yellow pixels`);
    }

    // 6. Escape to hide
    await page.keyboard.press('Escape');
    const isVisible = await page.isVisible('#ops-font.open');
    if (!isVisible) {
      log('PASS escape hides popup');
    } else {
      log('FAIL escape does not hide popup');
    }

  } catch (e) {
    log(`FAIL runtime error — ${e.message}`);
  } finally {
    await browser.close();
  }
}

run()
  .then(() => process.exit(failed ? 1 : 0))
  .catch((e) => {
  console.error(e);
  process.exit(1);
});

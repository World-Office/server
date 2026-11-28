// Gate probe for the page-setup ops module: Layout > Page Setup (pageSize / pageOrientation /
// pageMargins) wired through the host. The gate judges the CANVAS (the pages container sizes
// from the layout), the panel DOM and the #status text — not claims.
//
// Sizes: the engine lays out A4/A3/Letter/Legal ONLY (wo-renderer-wasm `PAGE_SIZES_PT`; an
// unknown name silently renders as A4), so the "select a smaller page" check uses Letter
// (1056 px < A4's 1123 px) instead of a fake A5 — and the panel must NOT offer A5.
// Margins: the engine applies the page margin to the text block's top offset (content_y) and
// the wrap width, NOT to the line x (body text starts at the paragraph indent) — so the
// honest margin proof is the first line moving DOWN exactly one inch (96 px at 96 dpi).
const { chromium } = require('@playwright/test');
const url = process.argv[2];

let failed = 0;
const log = (m) => {
  console.log(m);
  if (m.startsWith('FAIL')) failed++;
};

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.evaluate(() => window.woSetEditMode(true));
  await page.click('[role=tab]#tab-layout');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');

  const status = () => page.textContent('#status');
  const canvas = () => page.evaluate(() => {
    const c = document.querySelector('.page canvas');
    return { w: c.width, h: c.height };
  });
  // Caret position in canvas px (the overlay is positioned relative to .page).
  const caretXY = async () => {
    const c = await page.locator('.caret').boundingBox();
    const p = await page.locator('.page').first().boundingBox();
    return { x: c.x - p.x, y: c.y - p.y };
  };
  const panelOpen = () => page.evaluate(() =>
    document.querySelector('#ops-page-setup')?.classList.contains('open') === true);
  const panelDisplay = () => page.evaluate(() =>
    getComputedStyle(document.querySelector('#ops-page-setup')).display);
  // Read BEFORE the click: the status may already have changed by the time this is awaited.
  const waitChange = (prev) => page.waitForFunction(
    (p) => document.querySelector('#status').textContent !== p, prev);

  const check = async (name, ok, detail = '') => {
    log(`${ok ? 'PASS' : 'FAIL'} page-setup: ${name}${detail ? ' — ' + detail : ''}`);
  };
  const expectStatus = async (name, want) => {
    const s = await status();
    await check(name, s === want, `status=${JSON.stringify(s)}, want ${JSON.stringify(want)}`);
  };

  // ── (0) the three controls exist on the Layout tab, panel hidden at boot ────────────────
  for (const id of ['page-size', 'page-orientation', 'page-margins']) {
    await check(`#${id} exists on the layout tab`,
      (await page.locator(`#${id}`).count()) === 1);
  }
  await check('panel hidden at boot', (await panelDisplay()) === 'none', `display=${await panelDisplay()}`);
  let cv = await canvas();
  await check('A4 portrait canvas is 793×1123', cv.w === 793 && cv.h === 1123,
    `${cv.w}×${cv.h}`);

  // ── (1) page-size: the panel opens with the ENGINE's sizes (no fake A5), Letter applies ──
  let prev = await status();
  await page.click('#page-size');
  await waitChange(prev);
  await expectStatus('page-size click opens the panel', 'pick a page size');
  await check('panel is open', (await panelOpen()) === true);
  await check('panel visible (display block)', (await panelDisplay()) === 'block');
  await check('panel offers 4 sizes', (await page.locator('#ops-page-setup [data-size]').count()) === 4);
  await check('panel offers 2 orientations', (await page.locator('#ops-page-setup [data-orient]').count()) === 2);
  await check('panel offers 4 margin presets', (await page.locator('#ops-page-setup [data-margin]').count()) === 4);
  await check('panel does NOT offer A5 (the engine has no A5)',
    (await page.locator('#ops-page-setup [data-size="A5"]').count()) === 0);

  await page.click('#ops-page-setup [data-size="Letter"]');
  await page.waitForTimeout(150);
  await expectStatus('selecting Letter says pageSize ok (Letter)', 'pageSize ok (Letter)');
  cv = await canvas();
  await check('Letter canvas is 816×1056', cv.w === 816 && cv.h === 1056, `${cv.w}×${cv.h}`);
  await check('Letter is SHORTER than A4 (1056 < 1123)', cv.h < 1123, `h=${cv.h}`);

  await page.click('#ops-page-setup [data-size="A3"]');
  await page.waitForTimeout(150);
  await expectStatus('selecting A3 says pageSize ok (A3)', 'pageSize ok (A3)');
  cv = await canvas();
  await check('A3 canvas is 1123×1588', cv.w === 1123 && cv.h === 1588, `${cv.w}×${cv.h}`);
  await check('A3 is TALLER than A4 (1588 > 1123)', cv.h > 1123, `h=${cv.h}`);

  // ── (2) page-orientation: the button toggles, canvas follows ────────────────────────────
  await page.click('#page-orientation');
  await page.waitForTimeout(150);
  await expectStatus('orientation button toggles to landscape', 'pageOrientation ok (landscape)');
  cv = await canvas();
  await check('A3 landscape: width > height', cv.w > cv.h, `${cv.w}×${cv.h}`);

  await page.click('#ops-page-setup [data-size="A4"]');
  await page.waitForTimeout(150);
  await expectStatus('back to A4 keeps landscape', 'pageSize ok (A4)');
  cv = await canvas();
  await check('A4 landscape canvas is 1123×793', cv.w === 1123 && cv.h === 793, `${cv.w}×${cv.h}`);
  await page.click('#page-orientation');
  await page.waitForTimeout(150);
  await expectStatus('second toggle returns to portrait', 'pageOrientation ok (portrait)');
  cv = await canvas();
  await check('A4 portrait canvas is 793×1123', cv.w === 793 && cv.h === 1123, `${cv.w}×${cv.h}`);
  await page.click('#page-orientation');
  await page.waitForTimeout(150);
  cv = await canvas();
  await check('A4 LANDSCAPE canvas is exactly 1123×793', cv.w === 1123 && cv.h === 793,
    `${cv.w}×${cv.h}`);

  // ── (3) page-margins: panel presets, the text block moves down one inch, canvas unchanged ─
  await page.click('#page-orientation'); // back to portrait for the margin measurements
  await page.waitForTimeout(150);
  // Text first: the blank document has no glyphs, so a click finds no caret position.
  await page.locator('.page').first().click();
  await page.keyboard.type('margin probe');
  await page.waitForTimeout(150);
  // Click just inside the 1" margin: the nearest-glyph rule snaps the caret to the line START.
  await page.locator('.page').first().click({ position: { x: 98, y: 110 } });
  await page.waitForSelector('.caret');
  const c0 = await caretXY();
  await check('caret sits on the first line (~110 px down at 1" margin)',
    c0.y > 85 && c0.y < 125, `caret y=${c0.y.toFixed(1)} x=${c0.x.toFixed(1)}`);
  await check('the line starts at the 1" left margin (96 px), not at the paper edge',
    Math.abs(c0.x - 96) < 1, `caret x=${c0.x.toFixed(1)}`);

  prev = await status();
  await page.click('#page-margins');
  await waitChange(prev);
  await expectStatus('page-margins click opens the panel', 'pick a page margin');
  await check('panel is open again', (await panelOpen()) === true);

  await page.click('#ops-page-setup [data-margin="2 in"]');
  await page.waitForTimeout(150);
  await expectStatus('choosing 2 in says pageMargins ok (2 in)', 'pageMargins ok (2 in)');
  cv = await canvas();
  await check('margins do NOT resize the canvas (793×1123)', cv.w === 793 && cv.h === 1123,
    `${cv.w}×${cv.h}`);

  // The first line moved DOWN and RIGHT exactly one inch (96 px at 96 dpi): click just inside
  // the new margin and re-measure the line start.
  await page.locator('.page').first().click({ position: { x: 194, y: Math.round(c0.y) + 96 } });
  await page.waitForTimeout(150);
  const c1 = await caretXY();
  await check('first line moved down exactly 96 px (1" more margin)',
    Math.abs(c1.y - c0.y - 96) < 3, `caret y ${c0.y.toFixed(1)} → ${c1.y.toFixed(1)} (Δ=${(c1.y - c0.y).toFixed(1)})`);
  await check('the left margin moves the line right exactly 96 px (body text starts at content_x)',
    Math.abs(c1.x - c0.x - 96) < 1, `caret x ${c0.x.toFixed(1)} → ${c1.x.toFixed(1)} (Δ=${(c1.x - c0.x).toFixed(1)})`);

  // Round trip: back to 1 in, the first line returns to its original y.
  await page.click('#page-margins');
  await page.waitForTimeout(100);
  await page.click('#ops-page-setup [data-margin="1 in"]');
  await page.waitForTimeout(150);
  await expectStatus('choosing 1 in says pageMargins ok (1 in)', 'pageMargins ok (1 in)');
  await page.locator('.page').first().click({ position: { x: 98, y: Math.round(c0.y) } });
  await page.waitForTimeout(150);
  const c2 = await caretXY();
  await check('1 in restores the first line (Δ ≤ 3 px)',
    Math.abs(c2.y - c0.y) <= 3, `caret y ${c0.y.toFixed(1)} → ${c2.y.toFixed(1)}`);
  await check('1 in moves the line back to the 96 px margin',
    Math.abs(c2.x - c0.x) < 1, `caret x ${c0.x.toFixed(1)} → ${c2.x.toFixed(1)}`);

  // ── (4) the panel closes (Escape) ───────────────────────────────────────────────────────
  await page.keyboard.press('Escape');
  await page.waitForTimeout(100);
  await check('Escape closes the panel', (await panelOpen()) === false);
  await check('panel hidden again (display none)', (await panelDisplay()) === 'none');

  await check('no page errors', errors.length === 0, errors.join(' | '));
  await browser.close();

  if (failed === 0) {
    console.log('MODULE OK');
  } else {
    console.log(`MODULE: ${failed} FAILED`);
  }
  process.exit(failed ? 1 : 0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});

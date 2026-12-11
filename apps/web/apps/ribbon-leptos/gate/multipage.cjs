// Gate probe for OPS-MULTIPAGE: the multipage module — two-column grid and zoom fit.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} multipage: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };
  
  const status = () => page.textContent('#status');
  const r1 = (v) => Math.round(v * 10) / 10;

  // Helper to get bounding rect
  const box = (sel) => page.locator(sel).first().evaluate((el) => {
    const r = el.getBoundingClientRect();
    return { x: r.x, y: r.y, width: r.width, height: r.height, right: r.right, top: r.top, left: r.left };
  });

  // Helper to click and wait for status change
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };

  // Helper to check if pages are stacked (different tops) or side-by-side (same tops, different lefts)
  const pagesInfo = async () => {
    const pages = await page.evaluate(() => {
      const all = document.querySelectorAll('.page');
      return Array.from(all).map(el => {
        const r = el.getBoundingClientRect();
        return { top: r.top, left: r.left, right: r.right, bottom: r.bottom };
      });
    });
    return pages;
  };

  const containerBox = async () => {
    return await box('.pages');
  };

  // Set edit mode for Insert and Draw tabs
  await page.evaluate(() => window.woSetEditMode(true));
  await page.waitForTimeout(300);

  // ── 1. Setup: type "one" to get a single page
  await page.click('[role=tab]#tab-home');
  await page.locator('.page').first().click();
  await page.keyboard.type('one');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok');
  check('typed text reaches the document', (await status()) === 'insert ok', await status());

  // ── 2. Insert a page break and type "two" to get a second page
  await page.click('[role=tab]#tab-insert');
  await page.waitForSelector('#page-break', { state: 'attached', timeout: 10000 });
  await page.waitForTimeout(100);
  const pbStatus = await clickStatus('#page-break');
  check('page-break works', pbStatus === 'pageBreak ok', pbStatus);
  
  await page.locator('.page').nth(1).click();
  await page.keyboard.type('two');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok');
  check('second page created', (await status()) === 'insert ok', await status());

  // Verify we have 2 pages
  const pageCount = await page.evaluate(() => document.querySelectorAll('.page').length);
  check('document has 2 pages', pageCount === 2, `count = ${pageCount}`);

  // Check that initially pages are stacked (different tops)
  const pagesInitial = await pagesInfo();
  check('pages are initially stacked (different tops)', 
    pagesInitial.length >= 2 && Math.abs(pagesInitial[0].top - pagesInitial[1].top) > 1,
    `tops: ${pagesInitial.map(p => p.top.toFixed(1)).join(', ')}`);

  // ── 3. Home tab → #multiple-pages (should enable multi-page mode)
  await page.click('[role=tab]#tab-home');
  const mpStatus = await clickStatus('#multiple-pages');
  check('multiplePages status is correct', 
    mpStatus === 'multiplePages ok (2 columns)', 
    mpStatus);

  // Check if the multi class is on .pages
  const hasMultiClass = await page.evaluate(() => {
    const p = document.querySelector('.pages');
    return p ? p.classList.contains('multi') : false;
  });
  check('multi class is applied to .pages', hasMultiClass, `multi class present: ${hasMultiClass}`);

  // Check if the CSS is loaded
  const cssLoaded = await page.evaluate(() => {
    const styles = Array.from(document.querySelectorAll('style'));
    return styles.some(s => s.textContent.includes('.pages.multi'));
  });
  check('multipage CSS is loaded', cssLoaded, `CSS loaded: ${cssLoaded}`);

  // Check the display property of .pages
  const pagesDisplay = await page.evaluate(() => {
    const p = document.querySelector('.pages');
    return p ? getComputedStyle(p).display : 'not found';
  });
  check('pages display is grid in multi mode', pagesDisplay === 'grid', `display: ${pagesDisplay}`);

  // In multi-page mode, pages should be side-by-side
  await page.waitForTimeout(500); // Give time for CSS and zoom to apply
  const pagesMulti = await pagesInfo();
  const container = await containerBox();
  
  check('multi-page: both tops equal within 1px', 
    pagesMulti.length >= 2 && Math.abs(pagesMulti[0].top - pagesMulti[1].top) <= 1,
    `tops: ${pagesMulti.map(p => p.top.toFixed(1)).join(', ')}`);
  
  check('multi-page: lefts differ', 
    pagesMulti.length >= 2 && Math.abs(pagesMulti[0].left - pagesMulti[1].left) > 1,
    `lefts: ${pagesMulti.map(p => p.left.toFixed(1)).join(', ')}`);

  check('multi-page: right edge of page 2 <= container right + 1',
    pagesMulti.length >= 2 && pagesMulti[1].right <= container.right + 1,
    `page2.right=${pagesMulti[1].right.toFixed(1)}, container.right=${container.right.toFixed(1)}`);

  // ── 3b. With the View > Ruler bar shown (RULER moves #ops-ruler into .pages, above page 1):
  // the bar spans the row, the two pages keep sharing the next one. It stays shown from here on,
  // so the toggles below run with it present.
  await page.click('[role=tab]#tab-view');
  await page.waitForSelector('#ruler', { state: 'attached', timeout: 10000 });
  await clickStatus('#ruler');
  await page.waitForSelector('#ops-ruler.shown', { state: 'visible', timeout: 10000 });
  await page.waitForTimeout(300);
  const withRuler = await pagesInfo();
  check('multi-page with the ruler shown: the pages still share a row',
    withRuler.length === 2 && Math.abs(withRuler[0].top - withRuler[1].top) <= 1 && withRuler[0].left !== withRuler[1].left,
    `tops: ${withRuler.map((p) => r1(p.top)).join(', ')} lefts: ${withRuler.map((p) => r1(p.left)).join(', ')}`);
  const rulerAbovePages = await page.evaluate(() => {
    const bar = document.querySelector('#ops-ruler').getBoundingClientRect();
    return Array.from(document.querySelectorAll('.page')).every((p) => bar.bottom <= p.getBoundingClientRect().top + 1);
  });
  check('multi-page with the ruler shown: the bar sits above every page', rulerAbovePages);

  // ── 4. Draw tab → #draw-multiple-pages (should toggle to stacked)
  await page.click('[role=tab]#tab-draw');
  const toggleStatus1 = await clickStatus('#draw-multiple-pages');
  check('toggleMultiplePages first click status',
    toggleStatus1 === 'toggleMultiplePages ok (1 column)',
    toggleStatus1);

  // After toggle, pages should be stacked again
  await page.waitForTimeout(500);
  const pagesStacked = await pagesInfo();
  check('after toggle: pages are stacked (tops differ)',
    pagesStacked.length >= 2 && Math.abs(pagesStacked[0].top - pagesStacked[1].top) > 1,
    `tops: ${pagesStacked.map(p => p.top.toFixed(1)).join(', ')}`);

  // ── 5. Click #draw-multiple-pages again (should go back to side-by-side)
  const toggleStatus2 = await clickStatus('#draw-multiple-pages');
  check('toggleMultiplePages second click status',
    toggleStatus2 === 'toggleMultiplePages ok (2 columns)',
    toggleStatus2);

  // Verify side-by-side again
  await page.waitForTimeout(500);
  const pagesMulti2 = await pagesInfo();
  check('after second toggle: pages are side-by-side again',
    pagesMulti2.length >= 2 && Math.abs(pagesMulti2[0].top - pagesMulti2[1].top) <= 1,
    `tops: ${pagesMulti2.map(p => p.top.toFixed(1)).join(', ')}`);

  // ── 6. Click #fit-to-width afterwards (on View tab)
  // fit-to-width and multiple-pages live on the HOME tab's view group, not the View tab (see gate/view.cjs)
  await page.click('[role=tab]#tab-home');
  await page.waitForSelector('#fit-to-width', { state: 'attached', timeout: 10000 });
  await page.waitForTimeout(100);
  const fitStatus = await clickStatus('#fit-to-width');
  check('fit-to-width status',
    fitStatus.includes('fit to width'),
    fitStatus);

  // Check pages are still inside container
  await page.waitForTimeout(500);
  const pagesAfterFit = await pagesInfo();
  const containerAfterFit = await containerBox();
  
  for (let i = 0; i < Math.min(pagesAfterFit.length, 2); i++) {
    check(`after fit-to-width: page ${i+1} is inside container`,
      pagesAfterFit[i].right <= containerAfterFit.right + 1 &&
      pagesAfterFit[i].left >= containerAfterFit.left - 1,
      `page${i+1}: left=${pagesAfterFit[i].left.toFixed(1)}, right=${pagesAfterFit[i].right.toFixed(1)}, container: left=${containerAfterFit.left.toFixed(1)}, right=${containerAfterFit.right.toFixed(1)}`);
  }

  // ── 7. Test with single page document
  // Ctrl+A does not cross pages yet (an engine gap, XFAIL in gate/editor.cjs), so deleting the
  // text leaves page 2: go back to the one-page blank instead.
  await page.reload({ waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');
  await page.evaluate(() => window.woSetEditMode(true));
  await page.waitForTimeout(300);
  
  // Should now have only 1 page
  const pageCountSingle = await page.evaluate(() => document.querySelectorAll('.page').length);
  check('single page document', pageCountSingle === 1, `count = ${pageCountSingle}`);
  
  await page.click('[role=tab]#tab-home');
  const mpStatusSingle = await clickStatus('#multiple-pages');
  check('multiplePages with single page document',
    mpStatusSingle === 'multiplePages ok (2 columns — the document has one page)',
    mpStatusSingle);

  // ── 8. No page errors
  const pageErrors = await page.evaluate(() => {
    const pages = document.querySelectorAll('.page');
    let hasError = false;
    pages.forEach(p => {
      if (p.querySelector('canvas') === null) hasError = true;
    });
    return hasError;
  });
  check('no page errors (all pages have canvas)', !pageErrors, pageErrors ? 'some pages missing canvas' : `${pageCountSingle} page(s), all with a canvas`);

  // -- Final summary
  if (errors.length > 0) {
    console.log(`FAIL multipage: page errors: ${errors.join('; ')}`);
    failed++;
  }
  
  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})();

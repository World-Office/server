// Gate probe for PAGE_DECOR: the page-decor family (ops/page-decor.rs on the engine's
// insert-content-control / set-page-color, and the breaks panel over the engine's real break
// ops). What the MODEL holds decides: a content control lands as a `sdt_wraps` node around
// the caret's block (ids collision-free, verbatim sdtPr), the breaks panel's buttons run the
// same break ops the Insert tab runs (pageBreak → two laid-out pages), and what the model
// lacks is honest — a picked page color reports the engine's refusal (no <w:background> in
// the model). documentColors and openTheme are ALIVE (the engine's crate::theme model): the
// bare buttons open the panel's theme mode with their prompts, a gallery pick applies the
// scheme and the model carries it. Exit code is the gate result; every check asserts.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} page-decor: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  const model = async () => JSON.parse(await probe('model'));
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-page-decor')).display !== 'none');
  const mode = () => page.evaluate(() => document.querySelector('#ops-page-decor').dataset.mode);
  // Every family control here is a plain button click; the Layout tab owns pageColor,
  // documentColors, openBreaksPanel and openTheme, the Insert tab the content controls
  // dropdown (its first item's command is what a click dispatches).
  const TAB_LAYOUT = '[role=tab]#tab-layout';
  const TAB_INSERT = '[role=tab]#tab-insert';
  const TAB_OF = { '#insert-content-control': TAB_INSERT };
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(TAB_OF[sel] || TAB_LAYOUT);
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // A re-open repeats the status — wait for the panel, not a status change.
  const openPanel = async (sel) => {
    await page.click(TAB_OF[sel] || TAB_LAYOUT);
    await page.click(sel);
    await page.waitForSelector('#ops-page-decor.open');
    return status();
  };

  // ── 1. The document: one paragraph to wrap
  await page.evaluate(() => window.woSetEditMode(true));
  await page.waitForTimeout(300);
  await page.locator('.page').first().click();
  await page.keyboard.type('one');
  check('typing works', (await status()) === 'insert ok', await status());

  // ── 2. The content control: a sdt_wraps node around the caret's block
  let s = await clickStatus('#insert-content-control');
  check(
    'the content control lands with an exact status',
    s === 'insertContentControl ok (content control added)',
    s,
  );
  let m = await model();
  const wraps = m.sdt_wraps || [];
  check(
    'the wrap is in the model around block 0',
    wraps.length === 1 && wraps[0].start === 0 && wraps[0].end === 0,
    JSON.stringify(wraps),
  );
  check(
    'the wrap carries Word\'s verbatim sdtPr (w:id 1)',
    (wraps[0]?.pr || '').includes('<w:id w:val="1"/>'),
    wraps[0]?.pr,
  );
  check(
    'the wrapper adds no block of its own',
    m.blocks.length === 1 && JSON.stringify(m.blocks).includes('one'),
    `blocks ${m.blocks.length}`,
  );

  // ── 3. The breaks panel: opens in breaks mode; a page break really breaks the page
  s = await openPanel('#breaks');
  check(
    'the breaks button opens the panel',
    s === 'openBreaksPanel ok (pick a break)' && (await shown()) && (await mode()) === 'breaks',
    s,
  );
  s = await clickStatus('#br-page');
  check('the page-break helper works', s === 'pageBreak ok', s);
  check('the panel closed after the break', !(await shown()));
  m = await model();
  check('the break is in the model (two blocks)', m.blocks.length === 2, `blocks ${m.blocks.length}`);
  const pageCount = () => page.evaluate(() => document.querySelectorAll('.page').length);
  await page.waitForTimeout(200);
  check('two pages are laid out', (await pageCount()) === 2, `pages ${await pageCount()}`);

  // ── 4. The section breaks: the same engine ops the Insert tab runs
  s = await openPanel('#breaks');
  s = await clickStatus('#br-section');
  check('the section break works', s === 'insertSectionBreak ok', s);
  check('the panel closed after it', !(await shown()));
  s = await openPanel('#breaks');
  s = await clickStatus('#br-continuous');
  check('the continuous section break works', s === 'insertContinuousSectionBreak ok', s);
  m = await model();
  check('three breaks landed (four blocks)', m.blocks.length === 4, `blocks ${m.blocks.length}`);

  // ── 5. Page color: the swatch panel opens, a pick reports the honest gap
  s = await openPanel('#page-color');
  check(
    'the page-color button opens the panel as a color',
    s === 'pageColor ok (pick a page color)' && (await shown()) && (await mode()) === 'color',
    s,
  );
  s = await clickStatus('#pc-4472C4');
  check(
    'a picked swatch reports the engine\'s honest refusal',
    s === 'pageColor failed — the engine has no page background — a page color is <w:background> in document.xml, which the model does not keep yet',
    s,
  );
  check('the panel stays open after a refusal', await shown());
  await page.keyboard.press('Escape');
  check('Escape closes the panel', !(await shown()));

  // ── 6. Document colors and theme: ALIVE (the engine's crate::theme model) — the bare
  //       buttons open the panel's theme mode with their prompts; a gallery pick applies the
  //       scheme and the MODEL carries it (name + the 12 scheme colors).
  s = await clickStatus('#colors');
  check(
    'documentColors opens the theme panel with its prompt',
    s === 'documentColors ok (pick a scheme or color)' && (await shown()) && (await mode()) === 'theme',
    s,
  );
  s = await clickStatus('#th-Office');
  check('the Office pick applies the scheme', s === 'theme `Office` applied', s);
  m = await model();
  check(
    'the model carries the Office scheme',
    m.theme?.name === 'Office' && m.theme?.colors?.dk1 === '#000000' && m.theme?.colors?.accent1 === '#4472C4',
    JSON.stringify(m.theme),
  );
  check('the panel closed after the pick', !(await shown()));

  s = await clickStatus('#document-theme');
  check(
    'openTheme opens the theme panel with its prompt',
    s === 'openTheme ok (pick a theme)' && (await shown()) && (await mode()) === 'theme',
    s,
  );
  s = await clickStatus('#th-Forest');
  check('the Forest pick applies the scheme', s === 'theme `Forest` applied', s);
  m = await model();
  check(
    'the model carries the Forest scheme',
    m.theme?.name === 'Forest' && m.theme?.colors?.accent1 === '#3D6B35',
    JSON.stringify(m.theme),
  );
  check('the panel closed after the pick', !(await shown()));

  // ── 7. The family still edits after all that: the next control takes the next id
  s = await clickStatus('#insert-content-control');
  check(
    'the second content control lands',
    s === 'insertContentControl ok (content control added)',
    s,
  );
  m = await model();
  const wraps2 = m.sdt_wraps || [];
  check(
    'the second wrap takes the next id (no collision)',
    wraps2.length === 2 && (wraps2[1].pr || '').includes('<w:id w:val="2"/>'),
    JSON.stringify(wraps2),
  );

  // ── 8. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL page-decor: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});

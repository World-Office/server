// Gate probe for HEADERS: the Header & Footer family (ops/headers.rs on the engine's
// edit-header / edit-footer / close-header-footer / remove-header / remove-footer /
// different-first-page / different-odd-even / set-watermark). What the MODEL holds decides:
// the typed header/footer land in `body.header` / `body.footer` (`HeaderFooter{blocks}`, which
// serialize as word/header1.xml / word/footer1.xml), the watermark lives in the header as large
// grey text, the toggles land in the verbatim sectPr, the removes clear the region and refuse
// when there is nothing to remove. The one header is every page's furniture: the layout still
// lays out both pages under it. Exit code is the gate result; every check asserts.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} headers: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  const model = async () => JSON.parse(await probe('model'));
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-headers')).display !== 'none');
  const mode = () => page.evaluate(() => document.querySelector('#ops-headers').dataset.mode);
  const press = async (sel) => await page.getAttribute(sel, 'aria-pressed');
  // A checkbox click reports its new value; a button click changes the status.
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // The family's controls all live on the Layout tab (Watermark in Page Background, the rest in
  // Header & Footer); the page-break helper lives on Insert.
  const TAB_OF = { '#page-break': '[role=tab]#tab-insert' };
  const TAB_LAYOUT = '[role=tab]#tab-layout';
  const openButton = async (sel) => {
    await page.click(TAB_OF[sel] || TAB_LAYOUT);
    // A re-open repeats the status — wait for the panel, not a status change.
    await page.click(sel);
    await page.waitForSelector('#ops-headers.open');
    return status();
  };
  // Type into the panel's input and submit with Enter.
  const submit = async (text) => {
    await page.fill('#headers-value', text);
    const prev = await status();
    await page.press('#headers-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  const pageCount = () => page.evaluate(() => document.querySelectorAll('.page').length);

  // ── 1. The document: two pages, so "every page" means something
  await page.evaluate(() => window.woSetEditMode(true));
  await page.waitForTimeout(300);
  await page.locator('.page').first().click();
  await page.keyboard.type('one');
  check('typing works', (await status()) === 'insert ok', await status());
  await page.click('[role=tab]#tab-insert');
  const pb = await clickStatus('#page-break');
  check('the page-break helper works', pb === 'pageBreak ok', pb);
  check('two pages are laid out', (await pageCount()) === 2, `pages ${await pageCount()}`);
  await page.click(TAB_LAYOUT);

  // ── 2. The header button opens the panel in its mode; Escape closes it
  let s = await openButton('#edit-header');
  check('the header button opens the panel', s === 'editHeader ok (type the header text)' && (await shown()) && (await mode()) === 'header', s);
  await page.keyboard.press('Escape');
  check('Escape closes the panel', !(await shown()));
  s = await openButton('#edit-footer');
  check('the footer button opens the panel as a footer', s === 'editFooter ok (type the footer text)' && (await mode()) === 'footer', s);
  await page.keyboard.press('Escape');

  // ── 3. A blank header text is refused, honestly, and the panel stays for the fix
  s = await openButton('#edit-header');
  s = await submit('   ');
  check('a blank header text is refused', s === 'editHeader failed — type the header text', s);
  check('the panel stays open after a refusal', await shown());
  s = await submit('Confidential draft');
  check('the header lands with an exact status', s === 'editHeader ok (header "Confidential draft")', s);
  check('the panel closed', !(await shown()));
  let m = await model();
  check(
    'the header is in the model (HeaderFooter{blocks})',
    m.header?.blocks?.length === 1 && m.header.blocks[0].runs[0].text === 'Confidential draft',
    JSON.stringify(m.header),
  );
  check('the body is untouched', m.blocks.length === 2 && !JSON.stringify(m.blocks).includes('Confidential'), `blocks ${m.blocks.length}`);
  check('the one header is every page\'s furniture', (await pageCount()) === 2, `pages ${await pageCount()}`);

  // ── 4. The footer
  await openButton('#edit-footer');
  s = await submit('page footer');
  check('the footer lands with an exact status', s === 'editFooter ok (footer "page footer")', s);
  m = await model();
  check(
    'the footer is in the model',
    m.footer?.blocks?.length === 1 && m.footer.blocks[0].runs[0].text === 'page footer',
    JSON.stringify(m.footer),
  );

  // ── 5. The watermark lives in the header
  s = await openButton('#watermark');
  check('the watermark button opens the panel as a watermark', s === 'watermark ok (type the watermark text)' && (await mode()) === 'watermark', s);
  s = await submit('DRAFT');
  check('the watermark lands with an exact status', s === 'watermark ok (watermark "DRAFT" in the header)', s);
  m = await model();
  const wm = m.header?.blocks?.[1];
  check(
    'the watermark is in the header, large and grey',
    wm?.runs?.[0]?.text === 'DRAFT' && wm.runs[0].color === 'C0C0C0' && wm.runs[0].font_size === 144,
    JSON.stringify(wm),
  );
  check('the watermark keeps the header text', m.header.blocks[0].runs[0].text === 'Confidential draft', '');

  // ── 6. Close the session
  s = await clickStatus('#close-header-footer');
  check('close answers honestly', s === 'closeHeaderFooter ok (the header/footer editor is closed)', s);

  // ── 7. Different first page: the checkbox toggles, the sectPr flag follows
  check('the first-page checkbox starts unticked', (await press('#different-first-page')) === 'false', await press('#different-first-page'));
  s = await clickStatus('#different-first-page');
  check('the first-page toggle answers on', s === 'differentFirstPage ok (first page differs: on)', s);
  check('the first-page checkbox is ticked', (await press('#different-first-page')) === 'true', await press('#different-first-page'));
  m = await model();
  check('titlePg is in the verbatim sectPr', (m.raw_sect_pr || '').includes('<w:titlePg/>'), m.raw_sect_pr);
  s = await clickStatus('#different-first-page');
  check('the first-page toggle answers off', s === 'differentFirstPage ok (first page differs: off)', s);
  m = await model();
  check('titlePg is gone', !(m.raw_sect_pr || '').includes('titlePg'), m.raw_sect_pr);

  // ── 8. Different odd & even
  s = await clickStatus('#different-odd-even');
  check('the odd-even toggle answers on', s === 'differentOddEven ok (odd and even pages differ: on)', s);
  m = await model();
  check('evenAndOddHeaders is in the sectPr', (m.raw_sect_pr || '').includes('<w:evenAndOddHeaders/>'), m.raw_sect_pr);
  await clickStatus('#different-odd-even');
  m = await model();
  check('evenAndOddHeaders is gone', !(m.raw_sect_pr || '').includes('evenAndOddHeaders'), m.raw_sect_pr);

  // ── 9. Remove header and footer; a second remove is refused, honestly
  s = await clickStatus('#remove-header');
  check('the header is removed with an exact status', s === 'removeHeader ok (header removed)', s);
  m = await model();
  check('the header is gone from the model', m.header === null || m.header === undefined, JSON.stringify(m.header));
  s = await clickStatus('#remove-footer');
  check('the footer is removed with an exact status', s === 'removeFooter ok (footer removed)', s);
  m = await model();
  check('the footer is gone from the model', m.footer === null || m.footer === undefined, JSON.stringify(m.footer));
  s = await clickStatus('#remove-header');
  check('removing a missing header is refused', s === 'removeHeader failed — there is no header to remove', s);
  s = await clickStatus('#remove-footer');
  check('removing a missing footer is refused', s === 'removeFooter failed — there is no footer to remove', s);

  // ── 10. The family still edits after all that
  s = await openButton('#edit-header');
  s = await submit('one header, every page');
  check('the header edits again after the removes', s === 'editHeader ok (header "one header, every page")', s);
  m = await model();
  check('the new header is in the model', m.header?.blocks?.[0]?.runs?.[0]?.text === 'one header, every page', JSON.stringify(m.header));

  // ── 11. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL headers: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});

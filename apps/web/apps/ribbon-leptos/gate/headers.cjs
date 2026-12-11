// Gate probe for HEADERS: the Header & Footer family (ops/headers.rs on the engine's
// edit-header / edit-footer / close-header-footer / remove-header / remove-footer /
// different-first-page / different-odd-even / set-watermark). What the MODEL holds decides:
// the typed header/footer land in `body.header` / `body.footer` (`HeaderFooter{blocks}`, which
// serialize as word/header1.xml / word/footer1.xml), the watermark lives in the header as large
// grey text, the toggles land in the verbatim sectPr, the removes clear the region and refuse
// when there is nothing to remove. The one header is every page's furniture: the layout still
// lays out both pages under it — and the RENDER CHAIN proves it in pixels: the header band
// above the content box and the footer band below it are blank without the regions, gain ink
// with them on EVERY page (at the content box's left edge, the body's ink never moving), the
// watermark's 72 pt silver paints in the header band behind the body, the section flags pick
// each page's region (a different first page blanks page 1's bands, even-and-odd blanks the
// even page's — Word does not fall back to the default for a differing page), and the removes
// empty the bands again while the refused removes paint nothing. Exit code is the gate
// result; every check asserts.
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

  // ── The render chain's truth: the pages' canvas pixels ────────────────
  // Geometry is the app's own A4 at 96 dpi (793×1123, margin 72 pt → 96 px — the same
  // constants every render gate pins), read off the canvas so a different page size fails
  // loudly here. The header band is everything above the content box, the footer band
  // everything below it; the body's own ink is measured inside the content box only, so the
  // furniture can never be mistaken for it.
  const cv = await page.evaluate(() => {
    const c = document.querySelector('.page canvas');
    return { w: c.width, h: c.height };
  });
  check('the page is the app\'s A4 at 96 dpi', cv.w === 793 && cv.h === 1123, `${cv.w}×${cv.h}`);
  const M = 96;
  const HDR = [0, 0, cv.w, M];
  const FTR = [0, cv.h - M, cv.w, cv.h];
  // Dark-ink pixel count of one page's canvas rect (`i` indexes the laid-out pages).
  const ink = (i, [x0, y0, x1, y1]) =>
    page.evaluate(
      ([i, x0, y0, x1, y1]) => {
        const c = document.querySelectorAll('.page canvas')[i];
        const d = c.getContext('2d').getImageData(x0, y0, x1 - x0, y1 - y0).data;
        let n = 0;
        for (let k = 0; k < d.length; k += 4) if (d[k] < 128 && d[k + 1] < 128) n++;
        return n;
      },
      [i, x0, y0, x1, y1],
    );
  // Silver-ink count of a rect — the watermark's C0C0C0 fill, a solid band of it (never the
  // glyphs' own antialiasing, which is a ramp, not a plateau).
  const grey = (i, [x0, y0, x1, y1]) =>
    page.evaluate(
      ([i, x0, y0, x1, y1]) => {
        const c = document.querySelectorAll('.page canvas')[i];
        const d = c.getContext('2d').getImageData(x0, y0, x1 - x0, y1 - y0).data;
        let n = 0;
        for (let k = 0; k < d.length; k += 4)
          if (d[k] >= 170 && d[k] <= 210 && Math.abs(d[k] - d[k + 1]) <= 6 && Math.abs(d[k + 1] - d[k + 2]) <= 6) n++;
        return n;
      },
      [i, x0, y0, x1, y1],
    );
  // The topmost dark-ink row of the body's column strip (from the content box's top down):
  // where the body's first line starts. The furniture lives outside that box, so a header
  // landing must never move it.
  const topInk = (i) =>
    page.evaluate(
      ([i, m, h, x1]) => {
        const c = document.querySelectorAll('.page canvas')[i];
        const d = c.getContext('2d').getImageData(m, m, x1 - m, h - m).data;
        const w = x1 - m;
        for (let row = 0; row < h - m; row++)
          for (let col = 0; col < w; col++)
            if (d[(row * w + col) * 4] < 128 && d[(row * w + col) * 4 + 1] < 128) return m + row;
        return h;
      },
      [i, M, cv.h, 500],
    );
  // The leftmost dark-ink column of a rect: the header band's text starts at the content
  // box's left edge (96), never at the paper's edge.
  const leftInk = (i, [x0, y0, x1, y1]) =>
    page.evaluate(
      ([i, x0, y0, x1, y1]) => {
        const c = document.querySelectorAll('.page canvas')[i];
        const d = c.getContext('2d').getImageData(x0, y0, x1 - x0, y1 - y0).data;
        const w = x1 - x0;
        for (let col = 0; col < w; col++)
          for (let row = 0; row < y1 - y0; row++)
            if (d[(row * w + col) * 4] < 128 && d[(row * w + col) * 4 + 1] < 128) return x0 + col;
        return x1;
      },
      [i, x0, y0, x1, y1],
    );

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

  // The render truths before any furniture exists: both pages paint nothing above the content
  // box and nothing below it, and the body's first line is where the layout put it.
  check('a plain page paints nothing above the content box', (await ink(0, HDR)) === 0, String(await ink(0, HDR)));
  check('a plain page paints nothing below the content box', (await ink(0, FTR)) === 0, String(await ink(0, FTR)));
  check('the second page paints nothing above the content box either', (await ink(1, HDR)) === 0, String(await ink(1, HDR)));
  const bodyTop = await topInk(0);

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
  // Pixel truth: the header paints in the band above the content box, on EVERY page, at the
  // content box's left edge — and the body's ink never moves.
  check('the header paints in the band above the content box', (await ink(0, HDR)) > 0, String(await ink(0, HDR)));
  check('the header paints on every page', (await ink(1, HDR)) > 0, String(await ink(1, HDR)));
  check(
    'the header starts at the content box\'s left edge',
    (await leftInk(0, HDR)) >= 90 && (await leftInk(0, HDR)) <= 110,
    String(await leftInk(0, HDR)),
  );
  check('the header never moves the body', (await topInk(0)) === bodyTop, `${bodyTop} → ${await topInk(0)}`);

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
  // Pixel truth: the footer paints in the band below the content box, on every page, and the
  // body still has not moved.
  check('the footer paints in the band below the content box', (await ink(0, FTR)) > 0, String(await ink(0, FTR)));
  check('the footer paints on every page', (await ink(1, FTR)) > 0, String(await ink(1, FTR)));
  check('the footer never moves the body', (await topInk(0)) === bodyTop, `${bodyTop} → ${await topInk(0)}`);
  // The silver baseline before any watermark: the glyphs' own antialiasing, a handful of px.
  const grey0 = await grey(0, [0, 0, cv.w, 260]);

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
  // Pixel truth: the watermark is header furniture — its 72 pt silver text paints in the band
  // above the content box (it spans the page behind the body, exactly where Word puts it) and
  // the body's ink stays on top of it, unmoved.
  check('the watermark paints silver in the header band', (await grey(0, [0, 0, cv.w, 260])) > grey0 + 500, `silver ${grey0} → ${await grey(0, [0, 0, cv.w, 260])}`);
  check('the watermark never moves the body', (await topInk(0)) === bodyTop, `${bodyTop} → ${await topInk(0)}`);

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
  // Pixel truth: a different first page takes the FIRST page's region — the model has none
  // (the op toggles the flag and writes only the default pair), so page 1's bands go blank
  // (Word does not fall back to the default there) while page 2 keeps the default pair.
  check('a different first page paints no header on page 1', (await ink(0, HDR)) === 0, String(await ink(0, HDR)));
  check('a different first page paints no footer on page 1', (await ink(0, FTR)) === 0, String(await ink(0, FTR)));
  check('page 2 keeps its header', (await ink(1, HDR)) > 0, String(await ink(1, HDR)));
  check('page 2 keeps its footer', (await ink(1, FTR)) > 0, String(await ink(1, FTR)));
  s = await clickStatus('#different-first-page');
  check('the first-page toggle answers off', s === 'differentFirstPage ok (first page differs: off)', s);
  m = await model();
  check('titlePg is gone', !(m.raw_sect_pr || '').includes('titlePg'), m.raw_sect_pr);
  check('page 1\'s header comes back with the flag off', (await ink(0, HDR)) > 0, String(await ink(0, HDR)));
  check('page 1\'s footer comes back with the flag off', (await ink(0, FTR)) > 0, String(await ink(0, FTR)));

  // ── 8. Different odd & even
  s = await clickStatus('#different-odd-even');
  check('the odd-even toggle answers on', s === 'differentOddEven ok (odd and even pages differ: on)', s);
  m = await model();
  check('evenAndOddHeaders is in the sectPr', (m.raw_sect_pr || '').includes('<w:evenAndOddHeaders/>'), m.raw_sect_pr);
  // Pixel truth: even and odd pages take their own regions — the model has no even one, so the
  // even page's bands go blank while the odd (first) page keeps the default pair.
  check('the odd page keeps the default header', (await ink(0, HDR)) > 0, String(await ink(0, HDR)));
  check('the even page has no header of its own', (await ink(1, HDR)) === 0, String(await ink(1, HDR)));
  check('the even page has no footer of its own', (await ink(1, FTR)) === 0, String(await ink(1, FTR)));
  await clickStatus('#different-odd-even');
  m = await model();
  check('evenAndOddHeaders is gone', !(m.raw_sect_pr || '').includes('evenAndOddHeaders'), m.raw_sect_pr);
  check('the even page\'s header comes back with the flag off', (await ink(1, HDR)) > 0, String(await ink(1, HDR)));

  // ── 9. Remove header and footer; a second remove is refused, honestly
  s = await clickStatus('#remove-header');
  check('the header is removed with an exact status', s === 'removeHeader ok (header removed)', s);
  m = await model();
  check('the header is gone from the model', m.header === null || m.header === undefined, JSON.stringify(m.header));
  // Pixel truth: the band above the content box is empty on every page — the watermark went
  // with it (it lives in the header).
  check('removing the header empties the band on every page', (await ink(0, HDR)) === 0 && (await ink(1, HDR)) === 0, `${await ink(0, HDR)} / ${await ink(1, HDR)}`);
  check('the watermark is gone with the header', (await grey(0, [0, 0, cv.w, 260])) <= grey0 + 10, `silver ${await grey(0, [0, 0, cv.w, 260])} vs baseline ${grey0}`);
  s = await clickStatus('#remove-footer');
  check('the footer is removed with an exact status', s === 'removeFooter ok (footer removed)', s);
  m = await model();
  check('the footer is gone from the model', m.footer === null || m.footer === undefined, JSON.stringify(m.footer));
  check('removing the footer empties its band on every page', (await ink(0, FTR)) === 0 && (await ink(1, FTR)) === 0, `${await ink(0, FTR)} / ${await ink(1, FTR)}`);
  s = await clickStatus('#remove-header');
  check('removing a missing header is refused', s === 'removeHeader failed — there is no header to remove', s);
  s = await clickStatus('#remove-footer');
  check('removing a missing footer is refused', s === 'removeFooter failed — there is no footer to remove', s);
  check('the refused removes paint nothing', (await ink(0, HDR)) === 0 && (await ink(0, FTR)) === 0, `${await ink(0, HDR)} / ${await ink(0, FTR)}`);

  // ── 10. The family still edits after all that
  s = await openButton('#edit-header');
  s = await submit('one header, every page');
  check('the header edits again after the removes', s === 'editHeader ok (header "one header, every page")', s);
  m = await model();
  check('the new header is in the model', m.header?.blocks?.[0]?.runs?.[0]?.text === 'one header, every page', JSON.stringify(m.header));
  check('the new header paints on every page again', (await ink(0, HDR)) > 0 && (await ink(1, HDR)) > 0, `${await ink(0, HDR)} / ${await ink(1, HDR)}`);
  check('the body never moved through all of it', (await topInk(0)) === bodyTop, `${bodyTop} → ${await topInk(0)}`);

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

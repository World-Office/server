// Gate probe for LINKS: Insert > Link (DD-LINK's dialog) and References > Bookmark
// (ops/links.rs on the engine's insert-hyperlink / insert-bookmark). What is DRAWN decides:
// the linked word turns the Hyperlink blue and underlined while the rest stays black; the
// bookmark lands in the engine's catalogue (spans the selection, a point at a bare caret)
// and refuses what Word refuses. Exit code is the gate result; every check asserts.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} links: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-links')).display !== 'none');
  const mode = () => page.evaluate(() => document.querySelector('#ops-links').dataset.mode);
  const dialogOpen = async () => (await page.locator('#dialog-overlay').count()) > 0;
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // The bookmark button lives on the References tab (Captions); the LINK button now opens
  // the modal "Link settings" dialog (DD-LINK) from the Insert tab.
  const TAB_OF = { '#insert-bookmark': '[role=tab]#tab-references' };
  const openButton = async (sel) => {
    await page.click(TAB_OF[sel]);
    // A re-open repeats the status — wait for the panel, not a status change.
    await page.click(sel);
    await page.waitForSelector('#ops-links.open');
    return status();
  };
  // The Link dialog: the Insert tab's button opens the modal; wait for the window.
  const openLinkDialog = async () => {
    await page.click('[role=tab]#tab-insert');
    const prev = await status();
    await page.click('#insert-link');
    await page.waitForSelector('#dialog-overlay');
    await page.waitForSelector('#dialog-link');
    return prev;
  };
  // Fill the dialog's fields and OK it; returns the status after the close.
  const submitLink = async (address, tooltip) => {
    await page.fill('#link-address', address);
    if (tooltip !== undefined) await page.fill('#link-tooltip', tooltip);
    const prev = await status();
    await page.click('#dialog-ok');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // Type into the panel's input and submit with Enter.
  const submit = async (text) => {
    await page.fill('#link-value', text);
    const prev = await status();
    await page.press('#link-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // Keys reach the editor only from its own focus: click the page first (the click puts the
  // caret somewhere on the line; Home then starts from the line start).
  const focusEditor = () => page.locator('.page').first().click();
  // Select "def" in "abc def": the caret to the line start, four right, three with Shift.
  const selectDef = async () => {
    await focusEditor();
    await page.keyboard.press('Home');
    for (let i = 0; i < 4; i++) await page.keyboard.press('ArrowRight');
    for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
  };
  // The first line's ink, split into the black and the link-blue pixels: A4 at 72 pt margin
  // puts the first line's glyphs inside rows 80–130, columns 96–420.
  const ink = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(96, 80, 324, 50).data;
      const black = { n: 0, maxX: -1 };
      const blue = { n: 0, minX: 1e9, maxX: -1, bestRun: 0 };
      let run = 0;
      for (let y = 0; y < 50; y++) {
        run = 0;
        for (let x = 0; x < 324; x++) {
          const i = (y * 324 + x) * 4;
          const [r, g, b] = [d[i], d[i + 1], d[i + 2]];
          const inked = r < 245 || g < 245 || b < 245;
          // Link blue blended with white stays blue-over-red; black ink renders as exact grey.
          const linked = inked && b - r > 4;
          if (linked) {
            blue.n++;
            blue.minX = Math.min(blue.minX, x);
            blue.maxX = Math.max(blue.maxX, x);
            blue.bestRun = Math.max(blue.bestRun, ++run);
          } else {
            run = 0;
            if (inked) {
              black.n++;
              black.maxX = Math.max(black.maxX, x);
            }
          }
        }
      }
      return { black, blue };
    });

  // ── 1. The document
  await page.locator('.page').first().click();
  await page.keyboard.type('abc def');
  check('typing works', (await status()) === 'insert ok', await status());

  // ── 2. The bare buttons: Link opens the modal "Link settings" dialog, Bookmark the panel;
  // Escape closes either
  let s = await openLinkDialog();
  check('the link button opens the Link settings dialog',
    (await page.textContent('#dialog-title')) === 'Link settings' && (await dialogOpen()), s);
  check('the dialog carries the contract fields',
    (await page.locator('#link-external').count()) === 1 &&
    (await page.locator('#link-internal').count()) === 1 &&
    (await page.locator('#link-address').count()) === 1 &&
    (await page.locator('#link-place').count()) === 1 &&
    (await page.locator('#link-display').count()) === 1 &&
    (await page.locator('#link-tooltip').count()) === 1);
  await page.keyboard.press('Escape');
  await page.waitForSelector('#dialog-overlay', { state: 'detached' });
  check('Escape closes the dialog', !(await dialogOpen()));
  s = await openButton('#insert-bookmark');
  check('the bookmark button opens the panel as a bookmark', s === 'insertBookmark ok (type a bookmark name)' && (await mode()) === 'bookmark', s);
  await page.keyboard.press('Escape');

  // ── 3. Link a bare caret: refused, honestly, and the dialog stays for the fix
  await focusEditor();
  await page.keyboard.press('Home');
  await openLinkDialog();
  s = await submitLink('https://example.com');
  check('a bare caret is refused', s === 'link failed — select the text to link first', s);
  check('the dialog stays open after a refusal', await dialogOpen());
  await page.keyboard.press('Escape');
  await page.waitForSelector('#dialog-overlay', { state: 'detached' });

  // ── 4. Link "def": drawn blue and underlined, "abc " stays black
  await selectDef();
  check('the selection is "def"', (await probe('selected')) === 'def', await probe('selected'));
  await openLinkDialog();
  // The fresh selection shows up as the Display text (OO's "Selected text fragment").
  check('the Display prefills with the selected text fragment',
    (await page.inputValue('#link-display')) === 'def',
    JSON.stringify(await page.inputValue('#link-display')));
  s = await submitLink('   ');
  check('a blank address is refused', s === 'link failed — the link needs an address', s);
  check('the dialog stays open after the refusal', await dialogOpen());
  s = await submitLink('  https://example.com  ');
  check('the link lands with an exact status', s === 'link ok (linked "def" → https://example.com)', s);
  check('the dialog closed', !(await dialogOpen()));
  let k = await ink();
  check('"abc " is still black', k.black.n > 20, `black px ${k.black.n}`);
  check('"def" is link blue', k.blue.n > 20, `blue px ${k.blue.n}`);
  check('only "def" turned blue', k.blue.minX > k.black.maxX, `blue x≥${k.blue.minX}, black x≤${k.black.maxX}`);
  check('the link is underlined', k.blue.bestRun >= 15, `longest blue run ${k.blue.bestRun}px`);

  // ── 5. A bookmark spans the selection
  await selectDef();
  await openButton('#insert-bookmark');
  s = await submit('2bad');
  check('a bad name is refused', s === 'insertBookmark failed — a bookmark name starts with a letter, has no spaces and at most 40 chars', s);
  s = await submit('bm1');
  check('the bookmark lands with an exact status', s === 'insertBookmark ok (bookmark "bm1")', s);
  check('the engine has the bookmark (the dialog\u2019s data: position + hidden)',
    (await probe('bookmarks')) === '[{"id":"1","name":"bm1","para":0,"offset":4,"hidden":false}]',
    await probe('bookmarks'));

  // ── 6. A point bookmark at a bare caret, and Word's duplicate rule
  await focusEditor();
  await page.keyboard.press('Home');
  await openButton('#insert-bookmark');
  s = await submit('two');
  check('a point bookmark lands', s === 'insertBookmark ok (bookmark "two")', s);
  const cat = await probe('bookmarks');
  check('the engine has both bookmarks',
    cat === '[{"id":"1","name":"bm1","para":0,"offset":4,"hidden":false},{"id":"2","name":"two","para":0,"offset":0,"hidden":false}]',
    cat);
  await openButton('#insert-bookmark');
  s = await submit('bm1');
  check('a duplicate name is refused', s === 'insertBookmark failed — a bookmark named `bm1` already exists', s);
  await page.keyboard.press('Escape');

  // ── 7. The Link dialog is MODAL: a click outside does not close it, Escape does; the
  // bookmark panel still closes on an outside click; typing works after
  await openLinkDialog();
  // The dimmed overlay IS the outside: a click on it must not close the modal.
  await page.locator('#dialog-overlay').click({ position: { x: 8, y: 8 } });
  check('a click outside does not close the modal dialog', await dialogOpen());
  await page.keyboard.press('Escape');
  await page.waitForSelector('#dialog-overlay', { state: 'detached' });
  check('Escape closes the dialog', !(await dialogOpen()));
  const before = await status();
  await page.keyboard.type(' ghi');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
  check('typing works after the links', (await status()) === 'insert ok', await status());

  // ── 8. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL links: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});

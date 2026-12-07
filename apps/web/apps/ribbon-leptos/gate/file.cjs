// Gate probe for FILE: the File menu (Open / Save docx through Doc::open / Doc::to_docx) +
// textFromFile picker. Exit code is the gate result; every check asserts.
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
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} file: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const waitExact = (want, t = 15000) =>
    page.waitForFunction((w) => document.querySelector('#status')?.textContent === w, want, { timeout: t });
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  const model = () => probe('model');

  // ── 1. The File tab carries Open / Save / Download-As (OO backstage model) ──
  await page.click('[role=tab]#tab-file');
  await page.waitForSelector('#file-open', { timeout: 10000 });
  check('File tab shows Open', await page.locator('#file-open').count() > 0);
  check('File tab shows Save', await page.locator('#file-save').count() > 0);
  check('File tab shows Download As', await page.locator('#file-export').count() > 0);

  // ── 2. seed the document: click the page, type some text, then Save it ──
  //     The Save button in the File menu should call saveFile which serializes via to_docx.
  await page.locator('.page canvas').click({ position: { x: 100, y: 100 } });
  await page.keyboard.type('Hello File Save');
  await waitExact('insert ok');
  check('typed text for save test', (await status()) === 'insert ok', await status());

  const beforeSaveModel = await model();
  check('model before save is non-empty', beforeSaveModel.length > 100, `len=${beforeSaveModel.length}`);

  // Click Save button in the File menu
  await page.click('#file-save');
  await waitExact('saveFile ok');
  check('saveFile status is exact', (await status()) === 'saveFile ok', await status());

  // The save operation serializes the document. The model should still be the same.
  const afterSaveModel = await model();
  check('model unchanged after save', beforeSaveModel === afterSaveModel);

  // ── 3. Open test: click Open in the File menu to open BLANK_DOCX ──
  await page.click('#file-open');
  await waitExact('openFile ok');
  check('openFile status is exact', (await status()) === 'openFile ok', await status());

  // After opening, the model should be valid (blank document)
  const afterOpenModel = await model();
  check('model after open is valid', afterOpenModel.length > 0, `len=${afterOpenModel.length}`);

  // ── 4. textFromFile: the button is on the Insert tab ──
  //     For layer 3a, it returns an honest error (needs browser file picker).
  await page.click('[role=tab]#tab-insert');
  await page.waitForSelector('#text-from-file', { timeout: 5000 });
  
  const prevStatus = await status();
  await page.click('#text-from-file');
  // Wait for status to change to the textFromFile error
  await page.waitForFunction(
    (p) => document.querySelector('#status')?.textContent !== p && document.querySelector('#status')?.textContent.includes('textFromFile'),
    prevStatus,
    { timeout: 5000 }
  );
  
  const tfStatus = await status();
  check('textFromFile returns honest error', 
    tfStatus === 'textFromFile failed — text from file needs a browser file picker', 
    `status: ${tfStatus}`);

  check('no page errors', errors.length === 0, errors.join(' | '));

  await browser.close();
  process.exit(failed);
})();

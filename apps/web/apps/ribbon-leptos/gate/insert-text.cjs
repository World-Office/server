// Gate probe for the insert_text ops module.
// Date & Time (Layout > Header & Footer) and Symbol (Insert > Objects) insert the CURRENT date
// text / the picked symbol through the engine's insert_text; drop cap answers its honest
// pending status, text-from-file is driven through the sweep's one-shot hook, and text box /
// text art / equation are alive pick-a prompts — each opens the shapes panel with its exact
// prompt (their completion path is the shapes gate's, sections 2 and 6).
// Every FAIL line fails the gate (module-scope counter); page errors are FAILs.
const { chromium } = require('@playwright/test');

let failed = 0;
const log = (m) => {
  console.log(m);
  if (m.startsWith('FAIL')) failed++;
};
const check = (name, ok, detail) => log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`);

async function run() {
  const url = process.argv[2];
  const browser = await chromium.launch();
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));

  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');
  await page.evaluate(() => window.woSetEditMode(true));

  const status = () => page.textContent('#status');
  const selected = () => page.evaluate(() => window.woProbe('selected'));
  const today = () => page.evaluate(() => {
    const d = new Date();
    const p = (n) => String(n).padStart(2, '0');
    const months = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
    const days = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
    return {
      iso: `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`,
      eu: `${p(d.getDate())}.${p(d.getMonth() + 1)}.${d.getFullYear()}`,
      long: `${days[d.getDay()]}, ${d.getDate()} ${months[d.getMonth()]} ${d.getFullYear()}`,
    };
  });

  // ── 0. the caret must sit in a text run: type a prefix ──────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page').first().click();
  await page.keyboard.type('abc ');
  await page.waitForFunction(() => document.querySelector('#status').textContent === 'insert ok');
  const PREFIX = 'abc ';

  // ── 1. Date & Time: the button opens the panel; three formats insert today's date ────────
  await page.click('[role=tab]#tab-layout');
  let prev = await status();
  await page.click('#insert-date-time');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
  const openStatus = await status();
  check('insert-date-time opens the panel', openStatus === 'insertDateTime: pick a date format', openStatus);
  await page.waitForSelector('#ops-insert-text.open');
  check('panel is a popup, not a bar (position absolute)', await page.locator('#ops-insert-text').evaluate((el) => getComputedStyle(el).position) === 'absolute');
  check('panel offers 3 date formats', (await page.locator('#ops-insert-text .it-date').count()) === 3, `${await page.locator('#ops-insert-text .it-date').count()} formats`);
  const t0 = await today();
  check('iso button shows today', (await page.locator('#it-date-iso').textContent()) === t0.iso, await page.locator('#it-date-iso').textContent());
  check('eu button shows today', (await page.locator('#it-date-eu').textContent()) === t0.eu, await page.locator('#it-date-eu').textContent());

  await page.click('#it-date-iso');
  await page.waitForFunction(() => document.querySelector('#status').textContent.startsWith('insertDateTime'));
  const isoStatus = await status();
  check('iso status (inserted as text — the dialog inserts the field)', isoStatus === 'insertDateTime ok (inserted as text — the Date & time dialog inserts the field)', isoStatus);
  check('panel closes after the insert', (await page.locator('#ops-insert-text.open').count()) === 0);
  check('focus is back in the editor after the insert', await page.evaluate(() => document.activeElement?.id) === 'ime-bridge');
  await page.keyboard.press('Control+A');
  let sel = await selected();
  check('iso date is in the document (select all + probe)', sel === PREFIX + t0.iso, JSON.stringify(sel));
  await page.keyboard.press('End');

  const t1 = await today();
  await page.click('#insert-date-time');
  await page.waitForSelector('#ops-insert-text.open');
  await page.click('#it-date-eu');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p && document.querySelector('#status').textContent.startsWith('insertDateTime'), 'insertDateTime: pick a date format');
  await page.keyboard.press('Control+A');
  sel = await selected();
  check('eu date appended at the caret', sel === PREFIX + t0.iso + t1.eu, JSON.stringify(sel));
  await page.keyboard.press('End');

  const t2 = await today();
  await page.click('#insert-date-time');
  await page.waitForSelector('#ops-insert-text.open');
  await page.click('#it-date-long');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p && document.querySelector('#status').textContent.startsWith('insertDateTime'), 'insertDateTime: pick a date format');
  check('long status is the same honest text', (await status()) === 'insertDateTime ok (inserted as text — the Date & time dialog inserts the field)', await status());
  await page.keyboard.press('Control+A');
  sel = await selected();
  check('long date appended at the caret', sel === PREFIX + t0.iso + t1.eu + t2.long, JSON.stringify(sel));
  await page.keyboard.press('End');
  const AFTER_DATES = PREFIX + t0.iso + t1.eu + t2.long;

  // ── 2. Symbol: the panel's grid inserts the glyph as text ───────────────────────────────
  await page.click('[role=tab]#tab-insert');
  prev = await status();
  await page.click('#insert-symbol');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
  const symStatus = await status();
  check('insert-symbol opens the panel', symStatus === 'symbol: pick a symbol', symStatus);
  await page.waitForSelector('#ops-insert-text.open');
  const symCount = await page.locator('#ops-insert-text .it-sym').count();
  check('panel offers ~24 common symbols', symCount >= 24, `${symCount} symbols`);
  check('euro button is €', (await page.locator('#it-sym-euro').textContent()) === '€', await page.locator('#it-sym-euro').textContent());
  const expectedSymbols = ['©', '®', '™', '€', '£', '¥', '±', '×', '÷', '≈', '≠', '≤', '≥', '→', '←', '↑', '↓', '§', '¶', '†', '‡', '•', '…', '–', '—', '“', '”', '‘', '’'];
  const offered = await page.locator('#ops-insert-text .it-sym').allTextContents();
  check('every listed symbol is offered', expectedSymbols.every((s) => offered.includes(s)), offered.join(''));
  await page.click('#it-sym-euro');
  await page.waitForFunction(() => document.querySelector('#status').textContent.startsWith('symbol'));
  const euroStatus = await status();
  check('euro status', euroStatus === 'symbol ok (€ inserted as text)', euroStatus);
  await page.keyboard.press('Control+A');
  sel = await selected();
  check('€ is in the document after the dates', sel === AFTER_DATES + '€', JSON.stringify(sel));
  await page.keyboard.press('End');
  await page.click('#insert-symbol');
  await page.waitForSelector('#ops-insert-text.open');
  await page.click('#it-sym-arrow-right');
  await page.waitForFunction(() => document.querySelector('#status').textContent === 'symbol ok (→ inserted as text)');
  await page.keyboard.press('Control+A');
  sel = await selected();
  check('→ appended at the caret', sel === AFTER_DATES + '€→', JSON.stringify(sel));
  await page.keyboard.press('End');
  const AFTER_ALL = AFTER_DATES + '€→';
  // Escape closes the open panel
  await page.click('#insert-symbol');
  await page.waitForSelector('#ops-insert-text.open');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.querySelector('#ops-insert-text.open'));
  check('Escape closes the panel', (await page.locator('#ops-insert-text.open').count()) === 0);

  // ── 3. The family's honest answers: drop cap is pending (the engine run model has no
  //       frame-bound run), text-from-file is driven through the sweep's one-shot hook, and
  //       the three floating objects are alive pick-a prompts whose panel the shapes gate
  //       drives to completion ────────────────────────────────────────────────────────────────
  const PENDING =
    'dropCap ok (pending: a dropped capital is a frame-bound run, the engine run model has none)';
  await page.click('[role=tab]#tab-insert');
  prev = await status();
  await page.click('#insert-drop-cap');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
  check('#insert-drop-cap answers honestly pending', (await status()) === PENDING, await status());
  check(
    'drop cap opens no panel',
    (await page.locator('#ops-insert-text.open').count()) === 0 &&
      (await page.locator('#ops-shapes.open').count()) === 0,
  );

  // textFromFile: the sweep's one-shot hook (`window.__WO_TEXT_FROM_FILE__`) supplies the
  // "picked" file's text, so the gate drives the whole path without a real file dialog.
  const FILE_TEXT = 'from the picked file';
  await page.evaluate((t) => {
    window.__WO_TEXT_FROM_FILE__ = t;
  }, FILE_TEXT);
  prev = await status();
  await page.click('#text-from-file');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
  const ff = await status();
  check(
    'textFromFile inserts the picked text',
    ff === `textFromFile ok (${FILE_TEXT.length} chars inserted from the file)`,
    ff,
  );
  await page.keyboard.press('Control+A');
  sel = await selected();
  check('the file text is in the document', sel === AFTER_ALL + FILE_TEXT, JSON.stringify(sel));
  await page.keyboard.press('End');
  const AFTER_FILE = AFTER_ALL + FILE_TEXT;

  // Text box / text art / equation are ALIVE: each opens the shapes panel in its mode with
  // the exact pick-a prompt. Typing the text and landing it in the model is the shapes
  // gate's coverage (textBox/textArt there in its section 2, the equation in section 6) —
  // this gate pins the prompts and the panel-open behaviour.
  const prompts = [
    ['#insert-text-box', 'textBox', "textBox ok (type the text box's text)"],
    ['#insert-text-art', 'textArt', 'textArt ok (type the WordArt text)'],
    ['#insert-equation', 'equation', 'equation ok (type the equation in its linear form, e.g. E=mc^2)'],
  ];
  for (const [id, modeName, want] of prompts) {
    await page.click('[role=tab]#tab-insert');
    await page.click(id);
    await page.waitForSelector('#ops-shapes.open');
    const got = await status();
    const panelMode = await page.evaluate(() => document.querySelector('#ops-shapes').dataset.mode);
    check(`${id} opens the shapes panel with its prompt`, got === want && panelMode === modeName, `${got} mode ${panelMode}`);
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => !document.querySelector('#ops-shapes.open'));
  }
  check(
    'no insert-text panel opened by any of them',
    (await page.locator('#ops-insert-text.open').count()) === 0,
  );
  // An Err leaves the focus on the ribbon button (only real inserts refocus the editor): click
  // the page first so the select-all reaches the editor's input.
  await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
  await page.keyboard.press('Control+A');
  sel = await selected();
  check('the prompts and drop cap inserted nothing', sel === AFTER_FILE, JSON.stringify(sel));
  await page.keyboard.press('End');

  // ── 4. The fields family answers ok (a field is a computed run): exact status, nothing raw ──
  const ok = [
    ['#tab-layout', '#insert-field', 'insertField', 'insertField ok (type the field name)'],
    ['#tab-layout', '#insert-page-number', 'insertPageNumber', 'insertPageNumber ok (PAGE field in the header)'],
  ];
  for (const [tab, id, cmd, want] of ok) {
    await page.click(`[role=tab]${tab}`);
    let p2 = await status();
    await page.click(id);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, p2);
    check(`${id} ok`, (await status()) === want, await status());
  }

  check('no page errors', errors.length === 0, errors.join(' | '));
  await browser.close();
}

run()
  .then(() => {
    console.log(failed ? `\nMODULE: ${failed} FAILED` : '\nMODULE OK');
    process.exit(failed ? 1 : 0);
  })
  .catch((e) => {
    console.error('PROBE CRASHED', e);
    process.exit(1);
  });

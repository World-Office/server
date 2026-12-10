// Gate probe for the insert_text ops module.
// Date & Time (Layout > Header & Footer) and Symbol (Insert > Objects) insert the CURRENT date
// text / the picked symbol through the engine's insert_text; drop cap, text box, text art, text
// from file, equation, field and page number are owned with their exact honest Err status.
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

  // ── 3. the honest Errs: exact status, nothing inserted ─────────────────────────────────
  const errs = [
    ['#tab-insert', '#insert-drop-cap', 'dropCap', 'the engine has no drop-cap op (a dropped capital is a frame-bound run, not a paragraph property)'],
    ['#tab-insert', '#insert-text-box', 'textBox', 'the engine has no text-box op (a text box is a floating shape with text)'],
    ['#tab-insert', '#insert-text-art', 'textArt', 'the engine has no text-art op (WordArt is a styled floating shape)'],
    ['#tab-insert', '#text-from-file', 'textFromFile', 'text from file needs a browser file picker'],
    ['#tab-insert', '#insert-equation', 'equation', 'the engine has no equation op (OMML is stored, never laid out)'],
  ];
  for (const [tab, id, cmd, gap] of errs) {
    await page.click(`[role=tab]${tab}`);
    prev = await status();
    await page.click(id);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    const got = await status();
    check(`${id} honest Err`, got === `${cmd} failed — ${gap}`, got);
  }
  check('no panel opened by the Errs', (await page.locator('#ops-insert-text.open').count()) === 0);
  // An Err leaves the focus on the ribbon button (only real inserts refocus the editor): click
  // the page first so the select-all reaches the editor's input.
  await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
  await page.keyboard.press('Control+A');
  sel = await selected();
  check('the Errs inserted nothing', sel === AFTER_ALL, JSON.stringify(sel));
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

// Gate probe for #clear-formatting (Home > Font, command `clearFormatting`). The engine's own
// run-formatting read (woProbe('runfmt')) decides: bold, italic, underline and strikethrough are
// each really applied over the whole probe line (the selection is re-made before every apply —
// a ranged apply consumes it), then the clear resets every one of them while the TEXT survives
// byte-identical. Exit code is the gate result.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 30000 });

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} clear-formatting: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const runfmt = async () => JSON.parse(await probe('runfmt'));
  const modelText = () =>
    page.evaluate(() => JSON.parse(window.woProbe('model')).blocks.map((b) => (b.runs || []).map((r) => r.text).join('')).join('|'));
  // Click and wait until the STATUS moved (each command in the sequence answers its own text,
  // so adjacent clicks never repeat a status here).
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  const DOC = 'clear me';

  // ── 1. the probe line ──────────────────────────────────────────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
  await page.keyboard.type(DOC);
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe line', (await status()) === 'insert ok', await status());
  const before = await runfmt();
  check('the caret run starts clean', before.bold === false && before.italic === false && before.underline === 'none' && before.strikethrough === false, JSON.stringify(before));

  // ── 2. four run formats land on the whole line ────────────────────────────────────────────
  // A ranged apply consumes the selection, so re-select before every apply.
  const steps = [
    ['#bold', 'bold ok'],
    ['#select-all', 'selectAll ok'],
    ['#italic', 'italic ok'],
    ['#select-all', 'selectAll ok'],
    ['#underline', 'underline ok'],
    ['#select-all', 'selectAll ok'],
    ['#strikethrough', 'strike ok'],
    ['#select-all', 'selectAll ok'],
  ];
  for (const [sel, want] of steps) {
    const st = await clickStatus(sel);
    check(`${sel} answers "${want}"`, st === want, st);
  }
  const f = await runfmt();
  check('bold is on in the engine', f.bold === true, JSON.stringify(f));
  check('italic is on in the engine', f.italic === true, JSON.stringify(f));
  check('underline is on in the engine', f.underline !== 'none', JSON.stringify(f));
  check('strikethrough is on in the engine', f.strikethrough === true, JSON.stringify(f));

  // ── 3. the clear resets every one of them ─────────────────────────────────────────────────
  const st = await clickStatus('#clear-formatting');
  check('the control answers "clearFormatting ok"', st === 'clearFormatting ok', st);
  const c = await runfmt();
  check('the clear resets bold', c.bold === false, JSON.stringify(c));
  check('the clear resets italic', c.italic === false, JSON.stringify(c));
  check('the clear resets underline', c.underline === 'none', JSON.stringify(c));
  check('the clear resets strikethrough', c.strikethrough === false, JSON.stringify(c));
  check('the clear resets font family', c.fontName === null, JSON.stringify(c));
  check('the clear resets text colour', c.textColor === null, JSON.stringify(c));

  // ── 4. the text survives byte-identical ───────────────────────────────────────────────────
  check('the text is untouched', (await modelText()) === DOC, JSON.stringify(await modelText()));

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL clear-formatting: probe crashed — ${e.message}`);
  process.exit(1);
});

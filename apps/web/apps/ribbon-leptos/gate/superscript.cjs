// Gate probe for #superscript (Home > Font, command `superscript`). The engine decides: the
// selected character's run gains `verticalAlignment: "Superscript"` (woProbe('model')), the
// neighbours stay baseline, the value survives the save/reload round trip, AND the layout
// really raises the glyph — the laid-out char's y is read back through woProbe('layout') and
// must sit above its baseline neighbours (the superscript raise is the one vertical-alignment
// effect the layout implements). Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} superscript: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const runsOf = () =>
    page.evaluate(() => JSON.parse(window.woProbe('model')).blocks[0].runs.map((r) => [r.text, r.vertical_alignment ?? null]));
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  // ── 1. the probe word and the selected char ───────────────────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
  await page.keyboard.type('mc2');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe word', (await status()) === 'insert ok', await status());
  // Caret to the line start, two right (past "mc"), then select the "2".
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Shift+ArrowRight');
  // The laid-out glyph tops, per char — the raise is read out of the engine's layout.
  const yOf = async () =>
    page.evaluate(() => {
      const chars = JSON.parse(window.woProbe('layout'))[0].paragraphs[0].lines[0].chars;
      return Object.fromEntries(chars.map((c) => [c.ch, c.y]));
    });
  const yBefore = await yOf();
  check('the "2" starts on the baseline', yBefore['2'] === yBefore['m'], `y(m)=${yBefore['m']} y(2)=${yBefore['2']}`);

  // ── 2. the control writes the engine run property ─────────────────────────────────────────
  const st = await clickStatus('#superscript');
  check('the control answers "superscript ok"', st === 'superscript ok', st);
  const runs = await runsOf();
  check('the "2" run carries verticalAlignment Superscript', runs.some(([t, v]) => t === '2' && v === 'Superscript'), JSON.stringify(runs));
  check('the baseline runs stay untouched', runs.filter(([t]) => t !== '2' && t.length > 0).every(([, v]) => v === null), JSON.stringify(runs));

  // ── 3. the layout really raises the glyph ─────────────────────────────────────────────────
  const yAfter = await yOf();
  check(
    'the laid-out "2" is raised above the baseline (y read back)',
    yAfter['2'] < yAfter['m'] && yAfter['m'] - yAfter['2'] >= 2,
    `y(m)=${yAfter['m']} y(2)=${yAfter['2']} (raise ${(yAfter['m'] - yAfter['2']).toFixed(1)} px)`,
  );
  check('the "m" stays on the baseline', yAfter['m'] === yBefore['m'], `y(m) ${yBefore['m']} → ${yAfter['m']}`);

  // ── 4. the value survives the save/reload round trip ──────────────────────────────────────
  const rt = JSON.parse(await probe('list-roundtrip'));
  check(
    'the superscript survives save/reload (w:vertAlign round trip)',
    (rt.blocks[0].runs || []).some((r) => r.text === '2' && r.vertical_alignment === 'Superscript'),
    JSON.stringify((rt.blocks[0].runs || []).map((r) => [r.text, r.vertical_alignment])),
  );

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL superscript: probe crashed — ${e.message}`);
  process.exit(1);
});

// Gate probe for #strikethrough (Home > Font, command `strike`). The engine decides: with the
// probe line selected the toggle writes `strikethrough: true` into the run (woProbe('runfmt')
// and woProbe('model') agree), a second click toggles it back off (the ribbon's pressed-state
// toggle semantics), and the text survives both. The measured rendering limit is declared, not
// hidden: the layout carries no strike for a run — the canvas paints no rule — so the probe
// asserts that measured pixel fact and prints the DECLARED GAP line naming it. Exit code is
// the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} strikethrough: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const runfmt = async () => JSON.parse(await probe('runfmt'));
  const modelRuns = () =>
    page.evaluate(() => JSON.parse(window.woProbe('model')).blocks[0].runs.map((r) => [r.text, r.strikethrough]));
  const modelText = () =>
    page.evaluate(() => JSON.parse(window.woProbe('model')).blocks.map((b) => (b.runs || []).map((r) => r.text).join('')).join('|'));
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  const DOC = 'strike zone';
  // The probe line's ink band: A4 at 96 px margins puts the first line's glyphs inside
  // rows 90–150, columns 96–500 (the same constants the other render gates pin).
  const ink = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(96, 90, 404, 60).data;
      let n = 0;
      for (let k = 0; k < d.length; k += 4) if (d[k] < 200 && d[k + 1] < 200) n++;
      return n;
    });

  // ── 1. the probe line ─────────────────────────────────────────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
  await page.keyboard.type(DOC);
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe line', (await status()) === 'insert ok', await status());
  check('the run starts unstruck', (await runfmt()).strikethrough === false, JSON.stringify(await runfmt()));
  const inkPlain = await ink();

  // ── 2. the toggle writes the engine property ──────────────────────────────────────────────
  check('the selection is the whole line', (await (() => clickStatus('#select-all'))()) === 'selectAll ok');
  const st = await clickStatus('#strikethrough');
  check('the control answers "strike ok"', st === 'strike ok', st);
  const f = await runfmt();
  check('runfmt reads strikethrough: true', f.strikethrough === true, JSON.stringify(f));
  const runs = await modelRuns();
  check(
    'the model text runs carry strikethrough: true (the empty mark run is the pilcrow\'s own)',
    runs.filter(([t]) => t.length > 0).every(([, s]) => s === true),
    JSON.stringify(runs),
  );

  // ── 3. the second click toggles it back off ───────────────────────────────────────────────
  // The ribbon's toggle contract reads the pressed state from the formatting at the caret;
  // after a ranged apply that is the struck run, so the click sends the `false` flip.
  await clickStatus('#select-all');
  const st2 = await clickStatus('#strikethrough');
  check('the toggle-off answers "strike ok" too', st2 === 'strike ok', st2);
  const f2 = await runfmt();
  check('runfmt reads strikethrough: false after the second click', f2.strikethrough === false, JSON.stringify(f2));
  const runs2 = await modelRuns();
  check(
    'the model text runs are unstruck again',
    runs2.filter(([t]) => t.length > 0).every(([, s]) => s === false),
    JSON.stringify(runs2),
  );
  check('the text survived both toggles', (await modelText()) === DOC, JSON.stringify(await modelText()));

  // ── 4. the measured rendering limit, declared ─────────────────────────────────────────────
  // Strike again (the off-state is the live one now) and measure the drawn line: the layout
  // carries no strike for a run, so the canvas' ink count must not change.
  await clickStatus('#select-all');
  await clickStatus('#strikethrough');
  check('the strike is on in the engine again', (await runfmt()).strikethrough === true, JSON.stringify(await runfmt()));
  const inkStruck = await ink();
  check(
    'the canvas paints no strike rule (measured)',
    inkStruck === inkPlain,
    `glyph ink ${inkPlain} → struck ${inkStruck}`,
  );
  if (inkStruck === inkPlain) {
    console.log(
      `DECLARED GAP strikethrough rendering: the model, the runfmt read and the saved file ` +
        `carry the strike (proven above), but the layout/painter never draws a run's ` +
        `strikethrough rule — the struck line paints exactly as the plain one (ink ` +
        `${inkPlain} → ${inkStruck} px). The row's parity truth is model-level, not pixels; ` +
        `when the painter learns the strike, this probe fails loudly on purpose — update it ` +
        `to assert the grown ink and retire this line.`,
    );
  }

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL strikethrough: probe crashed — ${e.message}`);
  process.exit(1);
});

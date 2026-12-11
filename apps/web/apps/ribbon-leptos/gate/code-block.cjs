// Gate probe for #code-block (Home > Styles, command `codeBlock`). The engine decides: the
// paragraph's runs gain the monospace face and the light code background (woProbe('model') and
// woProbe('runfmt') agree), the paragraph gains the code spacing, and the BACKGROUND REALLY
// PAINTS — the canvas pixel count of the #F5F5F5 band is read before/after and must grow by
// orders of magnitude. Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} code-block: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const runfmt = async () => JSON.parse(await probe('runfmt'));
  const para = () =>
    page.evaluate(() => {
      const b = JSON.parse(window.woProbe('model')).blocks[0];
      return {
        runs: b.runs.map((r) => [r.text, r.font, r.highlight]),
        spacing: [b.properties?.spacing_before ?? null, b.properties?.spacing_after ?? null],
      };
    });
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  const DOC = 'code word';
  // The probe line's band: A4 at 96 px margins puts the first line inside rows 90–150,
  // columns 96–500. The code background (#F5F5F5) is a plateau of near-white grey, never a
  // glyph antialiasing ramp; the glyphs' own ink is counted separately.
  const px = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(96, 90, 404, 60).data;
      let grey = 0, dark = 0;
      for (let k = 0; k < d.length; k += 4) {
        const [r, g, b] = [d[k], d[k + 1], d[k + 2]];
        if (r >= 236 && r <= 250 && Math.abs(r - g) <= 3 && Math.abs(g - b) <= 3) grey++;
        if (r < 200 && g < 200) dark++;
      }
      return { grey, dark };
    });

  // ── 1. the probe line, plain ──────────────────────────────────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
  await page.keyboard.type(DOC);
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe line', (await status()) === 'insert ok', await status());
  const p0 = await para();
  check('the run starts faceless and unhighlighted', p0.runs.filter(([t]) => t).every(([, f, h]) => f === null && h === null), JSON.stringify(p0.runs));
  const plain = await px();

  // ── 2. the control restyles the paragraph in the engine ───────────────────────────────────
  await clickStatus('#select-all');
  const st = await clickStatus('#code-block');
  check('the control answers "codeBlock ok"', st === 'codeBlock ok', st);
  const p1 = await para();
  check(
    'every text run is Consolas now',
    p1.runs.filter(([t]) => t).every(([, f]) => f === 'Consolas'),
    JSON.stringify(p1.runs),
  );
  check(
    'every text run carries the #F5F5F5 code background',
    p1.runs.filter(([t]) => t).every(([, , h]) => h === '#F5F5F5'),
    JSON.stringify(p1.runs),
  );
  check('the paragraph gains the code spacing (80/80)', p1.spacing[0] === 80 && p1.spacing[1] === 80, JSON.stringify(p1.spacing));
  const f = await runfmt();
  check('runfmt reads the monospace face', f.fontName === 'Consolas', JSON.stringify(f));
  check('runfmt reads the highlight', f.highlight === '#F5F5F5', JSON.stringify(f));

  // ── 3. the code background really paints ──────────────────────────────────────────────────
  const coded = await px();
  check('the text ink stays on the page', coded.dark >= plain.dark - 5, `dark ${plain.dark} → ${coded.dark}`);
  check(
    'the #F5F5F5 band paints (pixel count grows)',
    coded.grey > plain.grey + 200,
    `grey ${plain.grey} → ${coded.grey}`,
  );

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL code-block: probe crashed — ${e.message}`);
  process.exit(1);
});

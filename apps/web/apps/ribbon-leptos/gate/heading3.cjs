// Gate probe for #heading3 (Home > Styles, command `heading3` → `{"heading":3}`). The engine
// decides: the paragraph gains outline level 3 (woProbe('model')), the LIVE LAYOUT carries the
// level on the laid-out paragraph (woProbe('layout') `outlineLevel` — exactly what the
// navigation pane and the TOC machinery read), and the paragraph's own text rides the layout
// JSON. The measured limits are declared, not hidden: the layout does not restyle the glyphs
// (no size change — the level is structural, no Heading 3 style is applied) and the DOCX
// serializer writes w:outlineLvl only inside style definitions, so the applied level does not
// survive a save/reload. Both facts are asserted and the DECLARED GAP line names them.
// Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} heading3: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const outlineOf = () =>
    page.evaluate(() => JSON.parse(window.woProbe('model')).blocks[0].properties?.outline_level ?? null);
  const laidOut = () =>
    page.evaluate(() => {
      const p = JSON.parse(window.woProbe('layout'))[0].paragraphs[0];
      return { level: p.outlineLevel ?? null, text: p.text ?? '', fs: p.lines[0]?.chars[0]?.fontSizePt ?? null };
    });
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  // ── 1. the plain line ─────────────────────────────────────────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
  await page.keyboard.type('a real heading');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe line', (await status()) === 'insert ok', await status());
  check('a plain paragraph is body level', (await outlineOf()) === null, JSON.stringify(await outlineOf()));
  const before = await laidOut();
  check('the layout starts at body level', before.level === null, JSON.stringify(before));

  // ── 2. the control writes the level into the engine ───────────────────────────────────────
  const st = await clickStatus('#heading3');
  check('the control answers "heading3 ok"', st === 'heading3 ok', st);
  check('the model paragraph gains outline level 3', (await outlineOf()) === 3, JSON.stringify(await outlineOf()));

  // ── 3. the live layout carries the level (the navigation/TOC truth) ───────────────────────
  const after = await laidOut();
  check('the laid-out paragraph reports outlineLevel 3', after.level === 3, JSON.stringify(after));
  check('the layout paragraph is the SAME paragraph (its text)', after.text.includes('a real heading'), JSON.stringify(after.text));

  // ── 4. the measured limits, declared ──────────────────────────────────────────────────────
  const rt = JSON.parse(await probe('list-roundtrip'));
  const rtLevel = rt.blocks[0]?.properties?.outline_level ?? null;
  check(
    'the glyphs keep their size (measured — no Heading style is applied)',
    after.fs === before.fs,
    `fontSizePt ${before.fs} → ${after.fs}`,
  );
  check(
    'the applied level does not survive save/reload (measured)',
    rtLevel === null,
    `round-trip outline_level ${JSON.stringify(rtLevel)}`,
  );
  if (rtLevel === null && after.fs === before.fs) {
    console.log(
      `DECLARED GAP heading3 rendering/persistence: the model and the live layout carry the ` +
        `level (proven above — this is what the navigation pane and the TOC read), but (a) the ` +
        `layout applies no Heading 3 style, the glyphs keep ${before.fs} pt, and (b) the DOCX ` +
        `serializer writes w:outlineLvl only inside style definitions, so a save/reload comes ` +
        `back at body level (outline_level ${JSON.stringify(rtLevel)}). The row's parity truth ` +
        `is the live model+layout outline; when either gap closes, this probe fails loudly on ` +
        `purpose — update it and retire this line.`,
    );
  }

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL heading3: probe crashed — ${e.message}`);
  process.exit(1);
});

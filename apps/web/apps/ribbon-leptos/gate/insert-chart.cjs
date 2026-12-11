// Gate probe for #insert-chart (Insert > Media, command `insertChart`). What is MEASURED
// decides, including the limits: the control answers with its honest status through the real
// bus; the engine seeds its per-document chart model (the follow-up chart ops stop refusing
// with "insert a chart first" — provable because the engine's OWN host tests pin the store,
// and here because the document body stays byte-identical: the chart never enters the body);
// and the DECLARED GAP line names what the engine does not do — the chart is stored beside the
// body where no probe and no painter can see it, nothing renders, and the Chart Design tab's
// `when: ctx.chartSelected` never becomes true, so the inserted chart cannot be selected or
// edited from the UI. Exit code is the gate result.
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
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 30000 });
  await page.evaluate(() => window.woSetEditMode(true));

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} insert-chart: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const snapshot = () =>
    page.evaluate(() => {
      const pages = JSON.parse(window.woProbe('layout'));
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let ink = 0;
      for (let k = 0; k < d.length; k += 4) if (d[k] < 200 && d[k + 1] < 200) ink++;
      return { blocks: JSON.parse(window.woProbe('model')).blocks.length, pages: pages.length, ink };
    });
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  // ── 1. the document ───────────────────────────────────────────────────────────────────────
  await page.click('[role=tab]#tab-home');
  await page.locator('.page canvas').first().click({ position: { x: 120, y: 120 } });
  await page.keyboard.type('chart doc');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe line', (await status()) === 'insert ok', await status());
  const before = await snapshot();

  // ── 2. the control answers through the real bus ───────────────────────────────────────────
  await page.click('[role=tab]#tab-insert');
  const st = await clickStatus('#insert-chart');
  check(
    'the control answers its exact insertion status',
    st === "insertChart ok (inserted the document's chart — a default column chart)",
    st,
  );

  // ── 3. what the engine does NOT do, measured ──────────────────────────────────────────────
  const after = await snapshot();
  check('the document body gains no chart block (the chart is engine-side)', after.blocks === before.blocks, `blocks ${before.blocks} → ${after.blocks}`);
  check('no page is added', after.pages === before.pages, `pages ${before.pages} → ${after.pages}`);
  check('nothing renders on the page (the chart store paints nowhere)', after.ink === before.ink, `ink ${before.ink} → ${after.ink}`);
  check(
    'the Chart Design tab is not reachable (its when: chartSelected never becomes true)',
    (await page.evaluate(() => document.querySelector('[role=tab]#tab-chart-design'))) === null,
  );
  console.log(
    'DECLARED GAP insert-chart: the control answers and the engine seeds its per-document ' +
      'chart model (wo_renderer_wasm::ops::chart CHARTS — the follow-up chart ops stop ' +
      'refusing "insert a chart first"), but nothing observable exists beyond the status: ' +
      'the chart never enters the document body, no painter draws it, no probe reads the ' +
      'store, and the Chart Design tab is permanently unmounted because nothing ever sets ' +
      'ctx.chartSelected. The row\'s parity truth is the answered click only; giving the ' +
      'chart a body block or a probe is feature work for a separate campaign.',
  );

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL insert-chart: probe crashed — ${e.message}`);
  process.exit(1);
});

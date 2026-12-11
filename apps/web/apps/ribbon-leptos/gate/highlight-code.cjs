// Gate probe for #highlight-code (Plugins > Plugin Tools, command `highlightCode`). What is
// MEASURED decides: the click goes through the real bus, the engine's `plugin-open` op
// validates the registry id (an unknown id is the engine's honest refusal — its host test pins
// that), and the panel that opens names the registry entry's own display name and run line.
// The plugin's actual highlighting behaviour is bundle-dependent (Phase 5 ecosystem work) —
// the DECLARED line names exactly how far this proof reaches. Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} highlight-code: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const panelShown = () =>
    page.evaluate(() => {
      const p = document.querySelector('#ops-plugins');
      return p !== null && getComputedStyle(p).display !== 'none';
    });
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  // ── 1. the control opens the plugin's panel through the real bus ──────────────────────────
  await page.click('[role=tab]#tab-plugins');
  const st = await clickStatus('#highlight-code');
  check(
    'the control answers with the registry entry\'s own words',
    st === 'highlightCode ok (Code Highlighter — highlights source code — the code panel (the engine stores highlight, not lexing))',
    st,
  );
  check('the plugin panel is open', await panelShown());
  check(
    'the panel names the plugin (Code Highlighter)',
    (await page.textContent('#ops-plugins .pl-title')) === 'Code Highlighter',
    await page.textContent('#ops-plugins .pl-title'),
  );
  check(
    'the panel shows the registry\'s run line',
    (await page.textContent('#ops-plugins .pl-note')).includes('highlights source code'),
    await page.textContent('#ops-plugins .pl-note'),
  );

  // ── 2. the document is untouched (opening a panel is not an edit) ─────────────────────────
  const m = JSON.parse(await page.evaluate(() => window.woProbe('model')));
  check('the document body is unchanged (a panel open is no edit)', (m.blocks || []).every((b) => (b.runs || []).every((r) => !r.text)), JSON.stringify(m.blocks).slice(0, 120));

  console.log(
    'DECLARED highlight-code: the proven contract is the answered click + the engine-validated ' +
      'plugin-open + the panel naming the registry entry. The highlighting behaviour itself is ' +
      'the plugin bundle\'s run stub (no lexing service is wired in this engine) — Phase 5 ' +
      'ecosystem work, not a parity target this probe can prove.',
  );

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL highlight-code: probe crashed — ${e.message}`);
  process.exit(1);
});

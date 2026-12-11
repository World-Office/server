// Gate probe for #insert-comment (Insert > Comments, command `addComment`). The MODEL decides
// (woProbe('model')): with "def" selected the thread lands in the catalogue (id, text, author,
// unresolved), Start/End anchor runs bracket exactly the selected word, the paragraph text is
// byte-identical, and the panel lists what the engine holds. Exit code is the gate result.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} insert-comment: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const status = () => page.textContent('#status');
  const probe = (w) => page.evaluate((x) => window.woProbe(x), w);
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-comments')).display !== 'none');
  const truth = async () => {
    const m = JSON.parse(await probe('model'));
    const runs = (m.blocks || []).flatMap((b) => b.runs || []);
    return {
      comments: (m.comments || []).map((c) => [c.id, c.text, c.resolved, c.author]),
      anchors: runs.filter((r) => r.comment_anchor).map((r) => r.comment_anchor),
      text: runs.map((r) => r.text).join(''),
    };
  };
  // Type into the panel's input and submit with Enter.
  const submit = async (text) => {
    await page.fill('#comment-value', text);
    const prev = await status();
    await page.press('#comment-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
    return status();
  };

  // ── 1. the document and the selection ─────────────────────────────────────────────────────
  await page.locator('.page').first().click();
  await page.keyboard.type('abc def');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok', null, { timeout: 8000 });
  check('typed the probe line', (await status()) === 'insert ok', await status());
  await page.keyboard.press('Home');
  for (let i = 0; i < 4; i++) await page.keyboard.press('ArrowRight');
  for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
  check('the selection is "def"', (await probe('selected')) === 'def', await probe('selected'));

  // ── 2. the Insert tab's control opens the panel for its input ─────────────────────────────
  await page.click('[role=tab]#tab-insert');
  const prev = await status();
  await page.click('#insert-comment');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 8000 });
  const st = await status();
  check('the control answers the addComment prompt', st === 'addComment ok (type the comment, then Enter)', st);
  check('the comments panel is open', await shown());
  const focused = await page
    .waitForFunction(() => document.activeElement?.id === 'comment-value', null, { timeout: 3000 })
    .then(() => true, () => false);
  check('the input has the keyboard', focused, await page.evaluate(() => document.activeElement?.id));

  // ── 3. the note lands in the engine with its anchors ──────────────────────────────────────
  const st2 = await submit('check this');
  check('the comment lands with an exact status', st2 === 'addComment ok (comment "check this" on "def")', st2);
  const t = await truth();
  check(
    'the model holds the thread (id 1, unresolved, the presence author)',
    JSON.stringify(t.comments) === JSON.stringify([['1', 'check this', false, 'Current User']]),
    JSON.stringify(t.comments),
  );
  check(
    'the anchors bracket the selection in run order',
    JSON.stringify(t.anchors) === JSON.stringify([{ Start: '1' }, { End: '1' }]),
    JSON.stringify(t.anchors),
  );
  check('the text is byte-identical', t.text === 'abc def', t.text);
  check('the selection is consumed', (await probe('selected')) === '', await probe('selected'));
  check('the panel lists the thread',
    (await page.evaluate(() => [...document.querySelectorAll('#comment-list .cm-item')].map((e) => e.id))).join() === 'comment-1',
    await page.evaluate(() => document.querySelector('#comment-list')?.textContent));

  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));
  await browser.close();
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => {
  console.log(`FAIL insert-comment: probe crashed — ${e.message}`);
  process.exit(1);
});

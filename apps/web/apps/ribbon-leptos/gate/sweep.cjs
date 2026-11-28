// Dead-command sweep: click EVERY ribbon control on EVERY tab through the real bus and record
// the `#status` it produces. Output is the xfail register: which commands are alive (ok), which
// answer an honest Err (failed — <reason>), and which are DEAD ("(not an engine op yet)").
//
// Not a pass/fail gate (no assertions): `bash gate/common.sh gate/sweep.cjs > register.json`.
// Exit 1 only on page errors (a control that traps is a bug whatever its status says).
const { chromium } = require('@playwright/test');
const url = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const page = await (await browser.newContext({ viewport: { width: 1600, height: 1000 } })).newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.split('\n')[0]));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 20000 });
  await page.evaluate(() => window.woSetEditMode(true));
  await page.locator('.page').first().click();
  await page.keyboard.type('sweep');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok');

  const tabs = await page.$$eval('[role=tab]', (els) => els.map((e) => ({ id: e.id, label: e.textContent.trim() })));
  const rows = [];
  let prev = await page.textContent('#status');
  for (const tab of tabs) {
    await page.click(`[role=tab]#${tab.id}`);
    await page.waitForTimeout(80);
    // Controls = the bus-dispatching elements. Collected before any click so panels a click
    // opens (font panel, find bar) are not themselves swept.
    const controls = await page.$$eval(
      '#toolbar [id]',
      (els) => els
        .filter((e) => ['BUTTON', 'SELECT', 'INPUT'].includes(e.tagName) && e.getAttribute('role') !== 'tab' && !e.disabled)
        .map((e) => ({ id: e.id, tag: e.tagName, type: e.type, title: e.title || '' })),
    );
    for (const c of controls) {
      const sel = `[id="${c.id}"]`; // no CSS.escape in Node; attribute selector is safe for any id
      let status = '';
      let how = 'click';
      try {
        if (c.tag === 'SELECT') {
          const v = await page.$eval(sel, (e) => [...e.options].map((o) => o.value).find((x) => x) ?? '');
          await page.selectOption(sel, v);
          how = `select ${v}`;
        } else if (c.tag === 'INPUT') {
          await page.click(sel);
        } else {
          await page.click(sel, { timeout: 2000 });
        }
        await page.waitForTimeout(70);
        status = (await page.textContent('#status')) ?? '';
      } catch (e) {
        status = `SWEEP-ERR ${e.message.split('\n')[0]}`;
      }
      // Close whatever the click opened and put the caret back in the document.
      await page.keyboard.press('Escape');
      await page.locator('.page').first().click({ position: { x: 60, y: 60 } }).catch(() => {});
      const changed = status !== prev;
      const cls = /not an engine op yet/.test(status)
        ? 'DEAD'
        : / failed — /.test(status)
          ? 'err'
          : / ok\b/.test(status)
            ? 'ok'
            : changed
              ? 'other'
              : 'NO-DISPATCH';
      rows.push({ tab: tab.label, id: c.id, title: c.title, how, status, cls });
      prev = status;
    }
  }
  await browser.close();
  const counts = {};
  for (const r of rows) counts[r.cls] = (counts[r.cls] ?? 0) + 1;
  console.log(JSON.stringify({ url, controls: rows.length, counts, pageErrors: errors, rows }, null, 1));
  process.exit(errors.length ? 1 : 0);
})().catch((e) => {
  console.error('SWEEP runtime error — ' + e.message);
  process.exit(1);
});

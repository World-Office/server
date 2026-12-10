// Gate probe for OPS-DISPLAY-MODE: the review module's Display Mode panel — Editing / Reviewing /
// Viewing write the edit mode the host hook writes; Viewing actually refuses edits.
// Exit code is the gate result; every check asserts something.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

const EDITING = 'displayMode ok (editing)';
const REVIEWING = 'displayMode ok (reviewing — editing on; change tracking is on)';
const VIEWING = 'displayMode ok (viewing — typing, paste and formatting are disabled)';
const REFUSED = 'the document is in Viewing mode';

(async () => {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));

  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');

  let failed = 0;
  const check = (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} display-mode: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const tabIds = () => page.evaluate(() =>
    Array.from(document.querySelectorAll('#ribbon-tabs .tab')).map((t) => t.id));
  const pressed = () => page.evaluate(() =>
    Array.from(document.querySelectorAll('#ops-review [data-mode]'))
      .filter((b) => b.getAttribute('aria-pressed') === 'true')
      .map((b) => b.dataset.mode));
  const panelShown = () => page.evaluate(() => getComputedStyle(document.querySelector('#ops-review')).display);
  const selected = () => page.evaluate(() => window.woProbe('selected'));
  const tab = (id) => page.click(`[role=tab]#tab-${id}`);

  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // A key that reaches the editor; the status is what the host wrote for it.
  const keyStatus = async (key) => {
    const before = await status();
    await page.keyboard.press(key);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
    return status();
  };
  const typeStatus = async (text) => {
    const before = await status();
    await page.keyboard.type(text);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
    return status();
  };
  // Open the panel and choose a mode.
  const choose = async (mode) => {
    await tab('collaboration');
    await page.waitForSelector('#display-mode', { state: 'attached', timeout: 10000 });
    const opened = await clickStatus('#display-mode');
    await page.click(`#ops-review [data-mode="${mode}"]`);
    await page.waitForFunction(() => getComputedStyle(document.querySelector('#ops-review')).display === 'none');
    return { opened, chosen: await status() };
  };

  await page.evaluate(() => window.woSetEditMode(true));
  await page.waitForTimeout(300);

  // ── 1. The button opens the three choices, the current mode pressed
  const editTabs = await tabIds();
  await tab('collaboration');
  await page.waitForSelector('#display-mode', { state: 'attached', timeout: 10000 });
  const opened = await clickStatus('#display-mode');
  check('the button opens the choices', opened === 'displayMode ok (choose a mode)', opened);
  await page.waitForFunction(() => getComputedStyle(document.querySelector('#ops-review')).display === 'block');
  const modes = await page.evaluate(() =>
    Array.from(document.querySelectorAll('#ops-review [data-mode]')).map((b) => b.dataset.mode));
  check('three choices in menu order', modes.join(',') === 'editing,reviewing,viewing', modes.join(','));
  check('Editing is pressed to begin with', (await pressed()).join(',') === 'editing', (await pressed()).join(','));

  // ── 2. Viewing: the status word for word, the panel closed, the editing tabs gone
  await page.click('#ops-review [data-mode="viewing"]');
  await page.waitForFunction(() => getComputedStyle(document.querySelector('#ops-review')).display === 'none');
  const viewing = await status();
  check('Viewing status is exact', viewing === VIEWING, viewing);
  check('a choice closes the panel', (await panelShown()) === 'none', await panelShown());
  check('Viewing is pressed', (await pressed()).join(',') === 'viewing', (await pressed()).join(','));
  await page.waitForFunction(() => document.querySelectorAll('#ribbon-tabs .tab').length < 11);
  const viewTabs = await tabIds();
  check('editing starts with 11 tabs', editTabs.length === 11, `${editTabs.length}: ${editTabs.join(',')}`);
  check('Viewing hides exactly Insert, Draw and Layout',
    editTabs.filter((t) => !viewTabs.includes(t)).sort().join(',') === 'tab-draw,tab-insert,tab-layout',
    `${viewTabs.length} left: ${viewTabs.join(',')}`);

  // ── 3. Viewing refuses edits: typed text, deletes, breaks, formatting shortcuts, paste, cut,
  //        and the ribbon's editing commands. The selection is the witness that nothing landed.
  await page.locator('.page').first().click();
  const before = await selected();
  const typed = await typeStatus('xyz');
  check('typed text is refused with an honest status', typed === `insert failed — ${REFUSED}`, typed);
  for (const [key, what] of [['Backspace', 'key Backspace'], ['Enter', 'key Enter'], ['Delete', 'key Delete'], ['Control+b', 'key b']]) {
    const s = await keyStatus(key);
    check(`${key} is refused`, s === `${what} failed — ${REFUSED}`, s);
  }
  const after = await selected();
  await keyStatus('Control+a');
  const all = await selected();
  check('nothing landed: the selection is still the boot text', all === before && !all.includes('xyz'),
    `${JSON.stringify(all)}`);
  await keyStatus('ArrowLeft');
  await keyStatus('ArrowRight');
  check('navigation still works in Viewing', / ok$/.test(await status()), await status());
  check('arrow keys left the text alone', (await selected()) === after, `${JSON.stringify(await selected())}`);

  const beforePaste = await status();
  await page.evaluate(() => {
    const dt = new DataTransfer();
    dt.setData('text/plain', 'pasted');
    document.querySelector('#ime-bridge').dispatchEvent(
      new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
  });
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, beforePaste);
  const pasted = await status();
  check('paste is refused', pasted === `paste failed — ${REFUSED}`, pasted);
  const cut = await keyStatus('Control+x');
  check('cut is refused', cut === `cut failed — ${REFUSED}`, cut);
  const bridge = await page.evaluate(() => document.querySelector('#ime-bridge').value);
  check('the input bridge holds nothing for later', bridge === '', JSON.stringify(bridge));

  await tab('home');
  const bold = await clickStatus('#bold');
  check("the ribbon's Bold is refused", bold === `bold failed — ${REFUSED}`, bold);
  const undo = await clickStatus('#undo');
  check('undo is refused', undo === `undo failed — ${REFUSED}`, undo);

  // ── 4. Editing: back to 11 tabs, typing lands
  const e = await choose('editing');
  check('Editing status is exact', e.chosen === EDITING, e.chosen);
  check('Editing is pressed', (await pressed()).join(',') === 'editing', (await pressed()).join(','));
  await page.waitForFunction(() => document.querySelectorAll('#ribbon-tabs .tab').length === 11);
  check('Editing brings the 11 tabs back', (await tabIds()).join(',') === editTabs.join(','), `${(await tabIds()).length} tabs`);
  await page.locator('.page').first().click();
  const landed = await typeStatus('x');
  check('typing works again', landed === 'insert ok', landed);
  await keyStatus('Control+a');
  const x = await selected();
  check('the typed character is in the document', x === 'x', JSON.stringify(x));

  // ── 5. Reviewing: editing on, and change tracking is really on (the model shows the span)
  const r = await choose('reviewing');
  check('Reviewing status is exact', r.chosen === REVIEWING, r.chosen);
  check('Reviewing is pressed', (await pressed()).join(',') === 'reviewing', (await pressed()).join(','));
  await page.waitForFunction(() => document.querySelectorAll('#ribbon-tabs .tab').length === 11);
  await page.locator('.page').first().click();
  const tracked = await typeStatus('y');
  check('typing works in Reviewing', tracked === 'insert ok', tracked);
  // The model dump round-trips through serde_json::Value, whose object map sorts keys
  // alphabetically — the span reads {"author":…,"date":…,"id":…,"kind":"Insertion"}, not the
  // struct's declaration order the old substring assumed. Parse instead: the typed character
  // must sit in a real insertion span — a Start marker carrying kind Insertion, closed by its
  // End marker (measured: exactly one of each after typing 'y').
  const marked = await page.evaluate(() => {
    let starts = 0;
    let ends = 0;
    const visit = (v) => {
      if (Array.isArray(v)) return v.forEach(visit);
      if (v && typeof v === 'object') {
        if (v.revision && v.revision.Start && v.revision.Start.kind === 'Insertion') starts++;
        if (v.revision && v.revision.End === 'Insertion') ends++;
        Object.values(v).forEach(visit);
      }
    };
    visit(JSON.parse(window.woProbe('model') || '{}'));
    return { starts, ends };
  });
  check('Reviewing really tracked the typed character (an insertion span is in the model)',
    marked.starts >= 1 && marked.ends >= 1, JSON.stringify(marked));

  // ── 6. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL display-mode: probe crashed — ${e.message.split('\n')[0]}`);
  process.exit(2);
});

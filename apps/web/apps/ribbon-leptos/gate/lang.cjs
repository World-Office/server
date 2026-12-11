// Gate probe for LANG: Home ▸ Language and Plugins ▸ Language (`#set-document-language`), Draw ▸
// Language (`#draw-set-language`, the `#draw-language-select` select), Insert ▸ Drop Cap, and the
// Layout tab's Columns / Line Numbers / Hyphenation (ops/lang.rs).
//
// The document language is a DISPLAY value — the engine has no language model — so what is
// proved is: the status is `ok` and says exactly what was stored and what it is (the wording is
// picked by id: the Draw select keeps its own), the picker shows the value, and the MODEL and the
// page's ink are untouched. Drop cap and line numbers answer the module's honest
// pending note (`ok (pending: …)` — the wording names exactly what the model lacks;
// ops/lang.rs). Hyphenation is REAL (R-HYPHENATION): the bare button says where the
// switch lives (the layout breaks words at the dictionary's points while the setting is
// on) and the 'Hyphenation ...' dialog opens over the engine's set-hyphenation op.
// `columns` SHIPPED (DD-COLUMNS): Layout ▸ Columns opens the Columns dialog — the engine flows
// the columns now.
// Exit code is the gate result; every check asserts.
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
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');
  await page.evaluate(() => window.woSetEditMode(true));

  let failed = 0;
  const check = (name, ok, detail) => {
    console.log(`${ok ? 'PASS' : 'FAIL'} lang: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const waitExact = (want, t = 15000) =>
    page
      .waitForFunction((w) => document.querySelector('#status')?.textContent === w, want, { timeout: t })
      .then(() => true, () => false);
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  // The buttons' status (both Language buttons, the picker's OK) and the Draw select's own.
  const OK = (code) => `setDocumentLanguage ok (${code} — a display value only — the engine has no language model)`;
  const SELECT_OK = (code) =>
    `setDocumentLanguage ok (${code} — the document language is a display value only — the engine has no language op)`;
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-lang')).display !== 'none');
  const pickerValue = () => page.$eval('#doc-lang', (e) => e.value);
  const stored = () => page.getAttribute('#ops-lang', 'data-language');
  const note = () => page.textContent('#doc-lang-value');
  // A ribbon control on ITS tab, then the exact status: a re-open repeats the status, so the
  // status is awaited by its text, never by a change.
  const TAB_OF = {
    '#set-document-language@home': '[role=tab]#tab-home',
    '#set-document-language@plugins': '[role=tab]#tab-plugins',
    '#draw-language-select': '[role=tab]#tab-draw',
    '#draw-set-language': '[role=tab]#tab-draw',
    '#insert-drop-cap': '[role=tab]#tab-insert',
    '#columns': '[role=tab]#tab-layout',
    '#line-numbers': '[role=tab]#tab-layout',
    '#hyphenation': '[role=tab]#tab-layout',
    '#hyphenation-dialog': '[role=tab]#tab-layout',
  };
  const onTab = async (key) => {
    const tab = TAB_OF[key];
    if ((await page.getAttribute(tab, 'aria-selected')) !== 'true') await page.click(tab);
    return key.split('@')[0];
  };
  const clickFor = async (key, expected) => {
    const sel = await onTab(key);
    await page.click(sel);
    const ok = await waitExact(expected);
    return ok && (await status()) === expected;
  };
  const selectFor = async (key, option, expected) => {
    const sel = await onTab(key);
    await page.selectOption(sel, option);
    const ok = await waitExact(expected);
    return ok && (await status()) === expected;
  };
  // The first line's black ink count (A4 at 72 pt margin puts its glyphs inside rows 80–130,
  // columns 96–420 — the links gate's window).
  const ink = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(96, 80, 324, 50).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i] < 245 || d[i + 1] < 245 || d[i + 2] < 245) n++;
      return n;
    });
  const sameModel = async (truth, what) => {
    const now = await probe('model');
    check(`${what} left the model untouched (a display value, no engine model)`, now === truth, now === truth ? '' : 'the model changed');
  };

  // ── 1. The document
  await page.locator('.page').first().click();
  await page.keyboard.type('abc def');
  check('typing works', (await status()) === 'insert ok', await status());
  const model0 = await probe('model');
  const ink0 = await ink();
  check('the language panel starts closed', !(await shown()));

  // ── 2. Home ▸ Language: the bare button stores the default and opens the picker on it
  check('Home ▸ Language answers ok with the honest wording', await clickFor('#set-document-language@home', OK('en-US')), await status());
  await page.waitForSelector('#ops-lang.open', { timeout: 5000 }).catch(() => {});
  check('the picker is open', await shown());
  check('the picker shows the stored value', (await pickerValue()) === 'en-US', await pickerValue());
  check('the panel carries the stored value', (await stored()) === 'en-US', await stored());
  const text = await note();
  check('the panel names the value and says it is display-only', text.includes('English – United States (en-US)') && text.includes('display value only') && text.includes('no language model'), text);
  const focused = await page
    .waitForFunction(() => document.activeElement?.id === 'doc-lang', null, { timeout: 3000 })
    .then(() => true, () => false);
  check('the picker has the keyboard', focused, await page.evaluate(() => document.activeElement?.id));
  await sameModel(model0, 'Home ▸ Language');
  check('Home ▸ Language moved no ink', (await ink()) === ink0, `${ink0} → ${await ink()}`);

  // ── 3. The picker: a choice is a draft until OK; OK stores it and closes
  await page.selectOption('#doc-lang', 'de-DE');
  check('a choice in the picker is only a draft', (await pickerValue()) === 'de-DE' && (await stored()) === 'en-US', `${await pickerValue()} / ${await stored()}`);
  check('the draft changes no status', (await status()) === OK('en-US'), await status());
  await page.click('#doc-lang-ok');
  check('OK stores the draft with an exact status', await waitExact(OK('de-DE')), await status());
  check('OK closed the picker', !(await shown()));
  check('the stored value is the draft', (await stored()) === 'de-DE', await stored());
  await sameModel(model0, 'the picker');
  check('the picker moved no ink', (await ink()) === ink0, `${ink0} → ${await ink()}`);

  // ── 4. A bare button stores the default again (the reference), and Escape closes
  check('Home ▸ Language again answers ok', await clickFor('#set-document-language@home', OK('en-US')), await status());
  await page.waitForSelector('#ops-lang.open', { timeout: 5000 }).catch(() => {});
  check('the picker re-opened on the default', (await shown()) && (await pickerValue()) === 'en-US' && (await stored()) === 'en-US', `${await pickerValue()} / ${await stored()}`);
  await page.keyboard.press('Escape');
  check('Escape closes the picker', !(await shown()));

  // ── 5. Plugins ▸ Language: the second button, the same display value
  check('Plugins ▸ Language answers ok with the honest wording', await clickFor('#set-document-language@plugins', OK('en-US')), await status());
  await page.waitForSelector('#ops-lang.open', { timeout: 5000 }).catch(() => {});
  check('Plugins ▸ Language opens the picker', await shown());
  await page.click('#doc-lang-cancel');
  check('Cancel closes the picker', !(await shown()));
  await sameModel(model0, 'Plugins ▸ Language');

  // ── 6. Draw ▸ Language: the select keeps its own wording (by id) and stores its value
  check('the Draw select answers ok with its own wording', await selectFor('#draw-language-select', 'fr-FR', SELECT_OK('fr-FR')), await status());
  await page.waitForSelector('#ops-lang.open', { timeout: 5000 }).catch(() => {});
  check('the Draw select opened the picker on its value', (await shown()) && (await pickerValue()) === 'fr-FR' && (await stored()) === 'fr-FR', `${await pickerValue()} / ${await stored()}`);
  const fr = await note();
  check('the panel shows the French value', fr.includes('French (fr-FR)'), fr);
  await sameModel(model0, 'the Draw select');
  // The Draw button: the default again, the picker stays open on it.
  check('the Draw button answers ok with the buttons\' wording', await clickFor('#draw-set-language', OK('en-US')), await status());
  check('the Draw button re-seeded the picker', (await shown()) && (await pickerValue()) === 'en-US' && (await stored()) === 'en-US', `${await pickerValue()} / ${await stored()}`);
  await sameModel(model0, 'the Draw button');
  // A click anywhere else closes the picker.
  await page.locator('.page').first().click();
  check('a click outside closes the picker', !(await shown()));
  check('no ink moved through the Draw tab', (await ink()) === ink0, `${ink0} → ${await ink()}`);

  // ── 7. Typing works after the language (the editor holds the keyboard again)
  const before = await status();
  await page.keyboard.type(' ghi');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
  check('typing works after the language', (await status()) === 'insert ok', await status());
  const model1 = await probe('model');
  check('typing did change the model (the probe is live)', model1 !== model0);

  // ── 8. Drop cap: the honest pending note — a dropped capital is a frame-bound run
  const CAP =
    'dropCap ok (pending: a dropped capital is a frame-bound run, the engine run model has none)';
  check('Insert ▸ Drop Cap answers its pending note', await clickFor('#insert-drop-cap', CAP), await status());
  await sameModel(model1, 'Drop Cap');

  // ── 9. Columns: the dialog opens (DD-COLUMNS — the engine flows the columns now);
  // line numbers keep their pending note; hyphenation is REAL (R-HYPHENATION): the
  // layout breaks words at the dictionary's points while the setting is on, and the
  // "Hyphenation ..." dialog (the hyphenation module) sets it — the bare button says so.
  check(
    'Layout ▸ Columns opens the Columns dialog',
    await clickFor('#columns', 'columnsDialog ok (dialog open)'),
    await status(),
  );
  check('the Columns dialog is up', (await page.locator('#dialog-columns').count()) === 1);
  await page.keyboard.press('Escape');
  await page.locator('#dialog-overlay').waitFor({ state: 'detached' });
  const gaps = [
    ['#line-numbers', 'lineNumbers ok (pending: the engine has no line numbering)'],
  ];
  for (const [key, expected] of gaps) {
    check(`${key} answers its pending note, with its reason`, await clickFor(key, expected), await status());
  }
  check(
    '#hyphenation answers where the switch lives (the engine hyphenates now)',
    await clickFor(
      '#hyphenation',
      "hyphenation ok (the layout breaks words at the dictionary's points while auto-hyphenation is on — the Hyphenation dialog sets it)",
    ),
    await status(),
  );
  const hyphLauncher = [
    ['#hyphenation-dialog', 'hyphenationDialog ok (dialog open)'],
  ];
  for (const [key, expected] of hyphLauncher) {
    check(
      `${key} opens the Hyphenation dialog`,
      await clickFor(key, expected),
      await status(),
    );
  }
  check('the Hyphenation dialog is up', (await page.locator('#dialog-hyphenation').count()) === 1);
  check(
    "the dialog shows OO's two boxes, both unticked (Word's defaults)",
    !(await page.locator('#hyphen-auto').isChecked()) &&
      !(await page.locator('#hyphen-caps').isChecked()),
  );
  await page.keyboard.press('Escape');
  await page.locator('#dialog-overlay').waitFor({ state: 'detached' });
  await sameModel(model1, 'the Layout tab');

  // ── 10. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL lang: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});

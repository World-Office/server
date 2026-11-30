// Gate probe for NOTES: the References tab's Footnote and Endnote buttons (ops/notes.rs over
// the notes family's engine ops). What the MODEL and the PIXELS say decides: insertFootnote
// lands a reference run at the caret — `footnote_rid`, its number as superscript text — and
// the note in the verbatim `word/footnotes.xml` part (`footnotes_raw`: Word's two separators
// plus a `<w:footnote>` carrying `<w:footnoteRef/>`); the number follows the document order
// (a reference inserted before another one takes its number and renumbers it). insertEndnote
// lands the display mark only (a superscript run tagged with Word's `EndnoteReference` style)
// and its status says so — the engine has no endnotes part, so the part stays untouched. Both
// answer `ok` with the number they took, typing continues after the reference, the pixel ink
// grows with each mark, and the selection puts the reference after the selected text.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} notes: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  const model = async () => JSON.parse(await probe('model'));
  // The runs of the first body paragraph: `(text, footnote_rid, superscript)` each.
  const runs = async () => {
    const m = await model();
    return m.blocks[0].runs.map((r) => [r.text ?? '', r.footnote_rid ?? null, r.vertical_alignment === 'Superscript']);
  };
  const text = async () => (await runs()).map((r) => r[0]).join('');
  const part = async () => (await model()).footnotes_raw;
  const footnoteIds = async () => ((await part()) ?? '').match(/<w:footnote w:id="\d+">/g) ?? [];
  // Ink on page 0: dark pixels over the whole page (the typed text plus every mark).
  const ink = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i] < 128 && d[i + 1] < 128) n++;
      return n;
    });
  // Click a References-tab control and wait until #status changed from `prev` — or already
  // reads `expected` (two inserts in a row may repeat a status text).
  const clickCommand = async (sel, expected) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction(
      ([p, e]) => document.querySelector('#status').textContent !== p || document.querySelector('#status').textContent === e,
      [prev, expected],
    );
    return status();
  };
  const FOOTNOTE_1 = 'insertFootnote ok (footnote 1 — reference in the text, note in word/footnotes.xml)';
  const FOOTNOTE_3 = 'insertFootnote ok (footnote 3 — reference in the text, note in word/footnotes.xml)';
  const ENDNOTE_1 = 'insertEndnote ok (endnote i — a display mark only — the engine has no endnotes part)';
  const eq = (a, b) => JSON.stringify(a) === JSON.stringify(b);

  // ── 1. The document: "abc def", the caret after "abc"
  await page.locator('.page').first().click();
  await page.keyboard.type('abc def');
  check('typing works', (await status()) === 'insert ok', await status());
  await page.keyboard.press('Home');
  for (let i = 0; i < 3; i++) await page.keyboard.press('ArrowRight');
  check('the document has no footnotes part yet', (await part()) == null, String(await part()));

  // ── 2. Insert Footnote: the reference run + the part, the status names the number
  const ink0 = await ink();
  await page.click('[role=tab]#tab-references');
  let s = await clickCommand('#insert-footnote', FOOTNOTE_1);
  check('the footnote button answers ok with the number', s === FOOTNOTE_1, s);
  check(
    'the model has the reference run after "abc"',
    eq(await runs(), [['', null, false], ['abc', null, false], ['1', '1', true], [' def', null, false]]),
    JSON.stringify(await runs())
  );
  let raw = await part();
  check('the part is written', typeof raw === 'string' && raw.startsWith('<?xml'), String(raw).slice(0, 60));
  check('the part carries Word\'s separators', raw.includes('w:type="separator" w:id="-1"') && raw.includes('w:type="continuationSeparator" w:id="0"'), String(raw).slice(0, 300));
  check('the part carries the note with its mark', raw.includes('<w:footnote w:id="1">') && raw.includes('<w:footnoteRef/>'), String(raw));
  check('the fresh note is empty (Word\'s: the mark and nothing after it)', !/<w:footnote w:id="1">[^]*?<\/w:footnote>/.exec(raw)[0].includes('<w:t'), String(raw));
  const ink1 = await ink();
  check('the reference number is drawn', ink1 > ink0, `ink ${ink0} → ${ink1}`);

  // ── 3. Typing continues after the reference
  const before = await status();
  await page.keyboard.type('X');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, before);
  check('typing works after the footnote', (await status()) === 'insert ok', await status());
  check('the X lands after the reference', (await text()) === 'abc1X def', await text());

  // ── 4. Insert Endnote: the display mark, the disclosure, the part untouched
  const ink2 = await ink();
  s = await clickCommand('#insert-endnote', ENDNOTE_1);
  check('the endnote button answers ok with its disclosure', s === ENDNOTE_1, s);
  const m = await model();
  const mark = m.blocks[0].runs[4];
  check('the mark is a superscript "i" at the caret', mark.text === 'i' && mark.vertical_alignment === 'Superscript', JSON.stringify(mark));
  check('the mark carries Word\'s EndnoteReference style', (mark.raw_rpr ?? '').includes('w:val="EndnoteReference"'), JSON.stringify(mark.raw_rpr));
  check('the mark is not a footnote reference', mark.footnote_rid == null, JSON.stringify(mark.footnote_rid));
  check('the footnotes part is untouched by the endnote', (await part()) === raw, (await part()) === raw ? '' : String((await part()).slice(-200)));
  const ink3 = await ink();
  check('the endnote mark is drawn', ink3 > ink2, `ink ${ink2} → ${ink3}`);

  // ── 5. Numbering follows the document order: a footnote at the line start is 1, the other 2
  await page.keyboard.press('Home');
  s = await clickCommand('#insert-footnote', FOOTNOTE_1);
  check('a footnote before the first one is number 1', s === FOOTNOTE_1, s);
  check(
    'the new reference is first, the old one renumbered to 2',
    eq(await runs(), [['1', '2', true], ['', null, false], ['abc', null, false], ['2', '1', true], ['X', null, false], ['i', null, true], [' def', null, false]]),
    JSON.stringify(await runs())
  );
  check('the part has both notes', eq(await footnoteIds(), ['<w:footnote w:id="1">', '<w:footnote w:id="2">']), (await part()).slice(-400));

  // ── 6. A second endnote before the first: the new one is i, the first becomes ii
  s = await clickCommand('#insert-endnote', ENDNOTE_1);
  check('an endnote at the line start is i', s === ENDNOTE_1, s);
  const r = await runs();
  check(
    'the marks renumber in document order',
    eq(r, [['1', '2', true], ['i', null, true], ['', null, false], ['abc', null, false], ['2', '1', true], ['X', null, false], ['ii', null, true], [' def', null, false]]),
    JSON.stringify(r)
  );
  check('still no endnotes part, two footnotes', (await footnoteIds()).length === 2 && (await model()).endnotes_raw === undefined, JSON.stringify(await footnoteIds()));

  // ── 7. A selection: the reference goes after the selected text, the selection is consumed
  // "def" selected backwards: End, then three Shift+ArrowLeft (the anchor at the line end).
  await page.keyboard.press('End');
  for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowLeft');
  check('the selection is "def"', (await probe('selected')) === 'def', await probe('selected'));
  s = await clickCommand('#insert-footnote', FOOTNOTE_3);
  check('a footnote after a selection is number 3', s === FOOTNOTE_3, s);
  check('the selection is consumed', (await probe('selected')) === '', await probe('selected'));
  check('the reference lands after "def"', (await text()) === '1iabc2Xii def3', await text());
  check('the part has three notes', eq(await footnoteIds(), ['<w:footnote w:id="1">', '<w:footnote w:id="2">', '<w:footnote w:id="3">']), JSON.stringify(await footnoteIds()));

  // ── 8. A third endnote at the end is iii (two marks before it)
  const ENDNOTE_3 = 'insertEndnote ok (endnote iii — a display mark only — the engine has no endnotes part)';
  s = await clickCommand('#insert-endnote', ENDNOTE_3);
  check('an endnote after two marks is iii', s === ENDNOTE_3, s);
  check('the document reads 1iabc2Xii def3iii', (await text()) === '1iabc2Xii def3iii', await text());

  // ── 9. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL notes: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});

// Gate probe for NOTES: the References tab's Footnote and Endnote buttons (ops/notes.rs over
// the notes family's engine ops). What the MODEL and the PIXELS say decides: insertFootnote
// lands a reference run at the caret — `footnote_rid`, its number as raised superscript ink —
// and the note in the verbatim `word/footnotes.xml` part (`footnotes_raw`: Word's two
// separators plus a `<w:footnote>` carrying `<w:footnoteRef/>`); the number follows the
// document order (a reference inserted before another one takes its number and renumbers
// it). insertEndnote lands the display mark only (a raised superscript run tagged with Word's
// `EndnoteReference` style) and its status says so — the engine has no endnotes part, so the
// part stays untouched. Both answer `ok` with the number they took, typing continues after
// the reference, and the render chain proves itself in pixels: the reference mark draws
// raised above the line's other ink, a plain page paints NOTHING at the foot, and each
// footnote adds the notes area at the page foot — Word's two-inch separator rule, one note
// line under it per reference (the note's number), the rule climbing one note line higher
// with every extra reference. Endnotes never touch the foot: endnotes go at the document's
// end, not the page's. Exit code is the gate result; every check asserts.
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
  // Dark-pixel count of a canvas rect `[x0, y0, x1, y1]` — the render chain's truth.
  const bandInk = ([x0, y0, x1, y1]) =>
    page.evaluate(([x0, y0, x1, y1]) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(x0, y0, x1 - x0, y1 - y0).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i] < 128 && d[i + 1] < 128) n++;
      return n;
    }, [x0, y0, x1, y1]);
  // The topmost dark-pixel row of a canvas rect (rect height when it is blank): the mark's
  // ink starts higher than the text's when the reference draws raised.
  const topInk = ([x0, y0, x1, y1]) =>
    page.evaluate(([x0, y0, x1, y1]) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(x0, y0, x1 - x0, y1 - y0).data;
      const w = x1 - x0;
      for (let row = 0; row < y1 - y0; row++)
        for (let col = 0; col < w; col++)
          if (d[(row * w + col) * 4] < 128 && d[(row * w + col) * 4 + 1] < 128) return y0 + row;
      return y1 - y0;
    }, [x0, y0, x1, y1]);
  // One canvas pixel's RGB, for the rule's exact 1-px edges.
  const pix = ([x, y]) =>
    page.evaluate(([x, y]) => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(x, y, 1, 1).data;
      return [d[0], d[1], d[2]];
    }, [x, y]);
  // The notes area's separator rule in the foot band: the topmost row dark at the content's
  // left edge, mid-rule and near its end (Word's two-inch rule) and bright past its width —
  // -1 when the band carries no rule (a page with no footnotes).
  const ruleRow = ({ h, m }) =>
    page.evaluate(([h, m]) => {
      const c = document.querySelector('.page canvas');
      const ctx = c.getContext('2d');
      const dark = (x, y) => {
        const d = ctx.getImageData(x, y, 1, 1).data;
        return d[0] < 128 && d[1] < 128;
      };
      const foot = h - m; // the content box's bottom edge (A4 at 96 dpi: 1027)
      for (let y = foot - 80; y <= foot + 2; y++)
        if (dark(m + 2, y) && dark(m + 96, y) && dark(m + 190, y) && !dark(m + 210, y)) return y;
      return -1;
    }, [h, m]);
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

  // The render truths before any note exists: a plain page paints nothing at the foot, and
  // the first line's topmost ink is the text's ascenders (no raised mark yet). Geometry is
  // the app's own A4 at 96 dpi (793×1123, margin 72 pt → 96 px — the same constants every
  // render gate pins), read off the canvas so a different page size fails loudly here.
  const cv = await page.evaluate(() => {
    const c = document.querySelector('.page canvas');
    return { w: c.width, h: c.height };
  });
  const g = { h: cv.h, m: 96 };
  check('the page is the app\'s A4 at 96 dpi', cv.w === 793 && cv.h === 1123, `${cv.w}×${cv.h}`);
  const foot = [g.m, g.h - g.m - 80, g.m + 220, g.h - g.m + 2];
  const foot0 = await bandInk(foot);
  check('a plain page paints nothing at the page foot', foot0 === 0, String(foot0));
  // The typed first line sits at the top of the content box (y = margin), plus headroom for
  // a raised mark and its box.
  const lineBand = [g.m, g.m - 10, g.m + 90, g.m + 20];
  const top0 = await topInk(lineBand);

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
  // Pixel truth of the reference mark: raised above the line's other ink (superscript), and
  // the notes area at the page foot: Word's separator rule plus the note line under it.
  const top1 = await topInk(lineBand);
  check('the reference mark draws raised above the line', top1 < top0, `topmost ink ${top0} → ${top1}`);
  const foot1 = await bandInk(foot);
  check('the footnote paints the notes area at the page foot', foot1 > foot0, `foot ink ${foot0} → ${foot1}`);
  const r1 = await ruleRow(g);
  check('Word\'s separator rule draws at the foot', r1 > 0, `rule row ${r1}`);
  const above = await pix([g.m + 2, r1 - 1]);
  const below = await pix([g.m + 2, r1 + 1]);
  check('the rule is exactly one pixel row', above[0] > 200 && below[0] > 200, `${above} / ${below}`);
  check(
    'the note line draws under the rule (the note\'s number)',
    (await bandInk([g.m, r1 + 2, g.m + 220, g.h - g.m + 2])) > 0,
    `ink under the rule: ${await bandInk([g.m, r1 + 2, g.m + 220, g.h - g.m + 2])}`
  );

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
  // The foot is a FOOTNOTE's place: the endnote's display mark adds nothing there.
  const foot2 = await bandInk(foot);
  check('the endnote adds nothing at the page foot', foot2 === foot1, `foot ink ${foot1} → ${foot2}`);
  check('the rule stays put for the endnote', (await ruleRow(g)) === r1, `rule row ${await ruleRow(g)}`);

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
  // Two references on the page: two note lines, the rule one note line (16 px) higher.
  const r2 = await ruleRow(g);
  check('the rule climbs one note line for the second reference', r2 === r1 - 16, `rule row ${r1} → ${r2}`);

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
  check('the second endnote leaves the foot alone', (await ruleRow(g)) === r2, `rule row ${await ruleRow(g)}`);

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
  const r3 = await ruleRow(g);
  check('three references, the rule three note lines high', r3 === r2 - 16, `rule row ${r2} → ${r3}`);

  // ── 8. A third endnote at the end is iii (two marks before it)
  const ENDNOTE_3 = 'insertEndnote ok (endnote iii — a display mark only — the engine has no endnotes part)';
  s = await clickCommand('#insert-endnote', ENDNOTE_3);
  check('an endnote after two marks is iii', s === ENDNOTE_3, s);
  check('the document reads 1iabc2Xii def3iii', (await text()) === '1iabc2Xii def3iii', await text());
  check('the third endnote leaves the foot alone', (await ruleRow(g)) === r3, `rule row ${await ruleRow(g)}`);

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

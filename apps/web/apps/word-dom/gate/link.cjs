// Flow "link" — Insert › Link, driving a real browser like the other flows. A person selects
// text, opens the Link dialog from the Insert tab, types an address and presses OK: the text
// becomes a link the model carries (a run naming a relationship, the relationship listing
// the address), the page shows underlined and coloured as an `<a href>`, and the saved file
// re-opens as a hyperlink. Every check asserts on the model (wo_model), the file Save
// produces (its document.xml and document.xml.rels) and the DOM (getComputedStyle) — never
// on a status string.
const L = require('./lib.cjs');

const SENTENCE = 'Visit Example';
const WORD = 'Example';
const ADDRESS = 'https://example.com/';
// Word's Hyperlink colour, as the page paints it (0563C1).
const LINK_RGB = 'rgb(5, 99, 193)';

const WORD_START = SENTENCE.indexOf(WORD);
const WORD_END = WORD_START + WORD.length;

// The runs of paragraph 0 that carry a link: their text, and the relationship each names.
const linkedRuns = (m) =>
  m.blocks[0].runs
    .filter((r) => r.hyperlink_rid)
    .map((r) => ({ text: r.text, rid: r.hyperlink_rid, underline: r.underline, color: r.color }));

// The relationship `rid` as the model lists it.
const relOf = (m, rid) => m.hyperlink_rels.find((r) => r.id === rid);

// What the page paints for the link: the anchor's text, href and computed style, next to the
// plain text of the same paragraph.
const linkPaint = (page) =>
  page.evaluate(() => {
    const p = document.querySelector('.page > [data-block="0"]');
    const a = p.querySelector('a[href]');
    const plain = [...p.querySelectorAll('span:not(.marker)')].find((s) => !s.querySelector('a'));
    if (!a || !plain) return { there: false, text: p.textContent.replace(/\u200B/g, '') };
    const cs = getComputedStyle(a);
    const ps = getComputedStyle(plain);
    return {
      there: true,
      href: a.getAttribute('href'),
      text: a.textContent,
      inLink: !!a.closest('span[data-link="1"]'),
      deco: cs.textDecorationLine,
      color: cs.color,
      plainColor: ps.color,
      plainDeco: ps.textDecorationLine,
      cursor: cs.cursor,
    };
  });

const isLinked = (m) => {
  const runs = linkedRuns(m);
  return (
    runs.length === 1 &&
    runs[0].text === WORD &&
    L.bodyParas(m)[0] === SENTENCE &&
    relOf(m, runs[0].rid)?.target === ADDRESS &&
    relOf(m, runs[0].rid)?.target_mode === 'External' &&
    relOf(m, runs[0].rid)?.rel_type.endsWith('/hyperlink')
  );
};

const isPainted = (paint) =>
  paint.there &&
  paint.href === ADDRESS &&
  paint.text === WORD &&
  paint.inLink &&
  paint.deco.includes('underline') &&
  paint.color === LINK_RGB &&
  paint.color !== paint.plainColor &&
  !paint.plainDeco.includes('underline');

L.run('link', '?doc=letter.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);

  // The sentence, typed through the editor's own path; then "Example" is selected with the
  // keyboard — the caret before it, Shift+End to the end of the line.
  await L.placeCaret(page, 0, 0);
  await L.type(page, SENTENCE);
  await L.placeCaret(page, 0, WORD_START);
  await L.press(page, 'Shift+End');
  const picked = (await L.domSel(page)).text;
  check('the text to link is selected with the keyboard', picked === WORD, JSON.stringify({ picked }));

  // ── the Insert tab's Link button and its dialog ─────────────────────────────────────────────
  await page.getByRole('button', { name: 'Insert', exact: true }).click();
  const linkGroup = page.locator('#panel-insert [role="group"][aria-label="Links"]');
  const linkBtn = linkGroup.getByRole('button', { name: 'Link', exact: true });
  const buttonThere = (await linkGroup.count()) === 1 && (await linkBtn.count()) === 1 && (await linkBtn.isVisible());
  const btnBox = await linkBtn.boundingBox();
  const icon = await linkBtn.evaluate((b) => {
    const s = b.querySelector('svg.icon');
    return s ? { w: s.getBoundingClientRect().width, stroke: getComputedStyle(s).stroke } : null;
  });
  await linkBtn.click();
  await page.waitForTimeout(150);
  const dialog = await page.evaluate(() => {
    const d = document.querySelector('[role="dialog"][aria-label="Insert Hyperlink"]');
    if (!d) return { there: false };
    const box = d.querySelector('#link-address');
    const r = box.getBoundingClientRect();
    return {
      there: true,
      visible: d.getClientRects().length > 0 && r.width > 0 && r.height > 0,
      modal: d.getAttribute('aria-modal') === 'true',
      address: !!box && box.tagName === 'INPUT' && (box.getAttribute('aria-label') || '') === 'Address',
      focused: document.activeElement === box,
      text: (d.querySelector('#link-text')?.textContent || '').trim(),
    };
  });
  check(
    'the Insert tab has a Link button that opens a dialog with an Address field',
    buttonThere &&
      !!btnBox &&
      btnBox.width > 0 &&
      !!icon &&
      icon.w >= 16 &&
      icon.w <= 20 &&
      dialog.there &&
      dialog.visible &&
      dialog.modal &&
      dialog.address &&
      dialog.focused &&
      dialog.text === WORD,
    JSON.stringify({ buttonThere, btnBox, icon, dialog }),
  );

  // ── the address, OK: the model carries the link ─────────────────────────────────────────────
  await page.fill('#link-address', ADDRESS);
  await page.click('#link-ok');
  await page.waitForTimeout(150);
  let m = await L.model(ctx);
  const runs = linkedRuns(m);
  const look = runs.length === 1 && runs[0].underline === 'Single' && runs[0].color === '0563C1';
  const othersPlain = m.blocks[0].runs.filter((r) => !r.hyperlink_rid).every((r) => r.color == null && r.underline == null);
  const closed = await page.evaluate(() => {
    const d = document.querySelector('[role="dialog"][aria-label="Insert Hyperlink"]');
    return !!d && getComputedStyle(d).display === 'none';
  });
  const selAfter = (await L.domSel(page)).text;
  check(
    'Insert › Link turns the selected text into a link to the address entered',
    isLinked(m) && look && othersPlain && closed && selAfter === WORD,
    JSON.stringify({ runs, rel: runs[0] && relOf(m, runs[0].rid), paras: L.bodyParas(m), closed, selAfter, caret: await L.call(ctx, 'wo_caret') }),
  );

  // ── what the page shows ─────────────────────────────────────────────────────────────────────
  const paint = await linkPaint(page);
  // A plain click on the link keeps the page (the caret goes there), it never navigates.
  const before = page.url();
  await page.locator('.page > [data-block="0"] a[href]').click();
  await page.waitForTimeout(100);
  const stayed = page.url() === before && (await page.locator('.page > p[data-block]').count()) === 1;
  const caretInLink = (await L.call(ctx, 'wo_caret')).split(':')[1];
  const caretNum = parseInt(caretInLink, 10);
  check(
    'the page shows the link underlined and coloured',
    isPainted(paint) && stayed && caretNum >= WORD_START && caretNum <= WORD_END && paint.cursor === 'pointer',
    JSON.stringify({ paint, stayed, caret: caretNum }),
  );
  check('a plain click on the link places the caret and stays on the page', stayed && caretNum >= WORD_START && caretNum <= WORD_END, JSON.stringify({ stayed, caretNum }));

  // ── Undo takes the link off, Redo puts it back — one step each ─────────────────────────────
  await L.press(page, 'Control+z');
  m = await L.model(ctx);
  const undone = linkedRuns(m).length === 0 && L.bodyParas(m)[0] === SENTENCE && (await page.locator('.page a[href]').count()) === 0;
  await L.press(page, 'Control+Shift+z');
  m = await L.model(ctx);
  const redone = isLinked(m) && (await page.locator('.page a[href]').count()) === 1;
  check('Undo takes the link off and Redo puts it back', undone && redone, JSON.stringify({ undone, redone }));

  // ── Save, re-open: the file carries a hyperlink to the address ────────────────────────────
  const saved = await L.saveAndReopen(ctx, 'link-saved.docx');
  const docXml = L.zipEntry(saved, 'word/document.xml');
  const relsXml = L.zipEntry(saved, 'word/_rels/document.xml.rels');
  const wrapper = /<w:hyperlink r:id="([^"]+)"><w:r>(?:<w:rPr>.*?<\/w:rPr>)?<w:t[^>]*>Example<\/w:t><\/w:r><\/w:hyperlink>/.exec(docXml || '');
  const rid = wrapper && wrapper[1];
  const relLine = rid && (relsXml || '').includes(`<Relationship Id="${rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="${ADDRESS}" TargetMode="External"/>`);
  const plainAround = (docXml || '').includes('<w:t xml:space="preserve">Visit </w:t>') && (docXml || '').includes('<w:t xml:space="preserve">Example</w:t>');
  m = await L.model(ctx);
  const reopened = isLinked(m);
  const repaint = await linkPaint(page);
  check(
    'the link survives Save and reopening the downloaded document as a hyperlink to the address',
    !!wrapper && !!relLine && plainAround && reopened && isPainted(repaint),
    JSON.stringify({ wrapper: wrapper && wrapper[0], relLine, reopened, repaint }),
  );
});

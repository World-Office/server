// Flow "para" — the Home tab's Paragraph group, driving a real browser like the other flows. A
// person aligns a paragraph, makes it a bulleted or a numbered list, indents it, and takes the
// list off again — and the page SHOWS the markers and the indents. Every check asserts on the
// model (wo_model: the paragraph's properties and the numbering definitions the engine created)
// and on the DOM as the browser paints it (getComputedStyle of the paragraph and of its ::before
// marker, getBoundingClientRect of the text), never on a status string.
const L = require('./lib.cjs');

const SENTENCE = 'Alpha beta gamma delta echo';
const SECOND = 'Second item';

// What the page paints for paragraph `block`: its list attributes, the ::before marker the CSS
// draws from them, the alignment, and where the text sits — the first run span's left edge
// measured from the PAGE's left edge (so a margin indent moves it like a list indent does), and
// the line's centre as a fraction of the paragraph's content box (0.5 = centred).
const paint = (page, block = 0) =>
  page.$eval(`.page > [data-block="${block}"]`, (p) => {
    const cs = getComputedStyle(p);
    const pr = p.getBoundingClientRect();
    const pg = p.closest('.page').getBoundingClientRect();
    const span = p.querySelector('span:not(.marker)');
    const sr = span ? span.getBoundingClientRect() : null;
    const pad = parseFloat(cs.paddingLeft) || 0;
    const inner = pr.width - pad - (parseFloat(cs.paddingRight) || 0);
    return {
      marker: p.getAttribute('data-marker'),
      list: p.getAttribute('data-list'),
      level: p.getAttribute('data-level'),
      before: getComputedStyle(p, '::before').content,
      textAlign: cs.textAlign,
      paddingLeft: cs.paddingLeft,
      textIndent: cs.textIndent,
      textLeft: sr ? sr.left - pg.left : null,
      textCenter: sr && sr.width ? (sr.left + sr.width / 2 - pr.left - pad) / inner : null,
    };
  });

const quoted = (s) => JSON.stringify(s); // how Chrome reports a content string

const paraProps = (m, i = 0) => m.blocks[i].properties || {};

// The paragraph's list in the model: which definition it names and how that definition's level
// renders (a bullet glyph or a counter) — what the DOM marker is derived from.
const listInModel = (m, i = 0) => {
  const props = paraProps(m, i);
  if (props.num_id === null || props.num_id === undefined || props.num_id === 0) return { plain: true };
  const numbering = m.numbering;
  const num = numbering && numbering.nums.find((n) => n.num_id === props.num_id);
  const abs = num && numbering.abstract_nums.find((a) => a.abstract_num_id === num.abstract_num_id);
  const lvl = abs && abs.levels.find((l) => l.ilvl === (props.ilvl || 0));
  return {
    plain: false,
    numId: props.num_id,
    ilvl: props.ilvl,
    fmt: lvl ? lvl.num_fmt : null,
    text: lvl ? lvl.lvl_text : null,
    nums: numbering ? numbering.nums.length : 0,
  };
};

const pressed = (page, name) =>
  page.$eval(`button[aria-label="${name}"]`, (b) => b.getAttribute('aria-pressed'));

L.run('para', '?doc=letter.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);

  // ── the Paragraph group's furniture on the Home tab ──────────────────────────────────────────
  const g = await page.evaluate(() => {
    const g = [...document.querySelectorAll('[role="group"]')].find(
      (e) => e.getAttribute('aria-label') === 'Paragraph',
    );
    if (!g) return { there: false };
    const vis = (el) => !!el && el.getClientRects().length > 0 && el.getBoundingClientRect().width > 0;
    const has = (name) =>
      [...g.querySelectorAll('button')].some(
        (b) => (b.getAttribute('aria-label') || '') === name && vis(b),
      );
    const cap = g.querySelector('.caption');
    return {
      there: true,
      group: vis(g),
      caption: cap ? cap.textContent.trim() : '',
      left: has('Align left'),
      centre: has('Align centre'),
      right: has('Align right'),
      justify: has('Justify'),
      bullets: has('Bullets'),
      numbering: has('Numbering'),
      increase: has('Increase indent'),
      decrease: has('Decrease indent'),
      noList: has('No list'),
    };
  });
  check(
    'the Home tab has a Paragraph group with Left, Center, Right and Justify, Bullets, Numbering, Increase indent and Decrease indent',
    g.there && g.group && g.caption === 'Paragraph' && g.left && g.centre && g.right && g.justify && g.bullets && g.numbering && g.increase && g.decrease && g.noList,
    JSON.stringify(g),
  );

  // The paragraph every check works on — typed through the editor's own path.
  await L.placeCaret(page, 0, 0);
  await L.type(page, SENTENCE);
  const plain = await paint(page, 0);
  const plainM = await L.model(ctx);
  // The text starts at the page's content edge (its 3.17 cm padding, 120 px): no indent at all.
  const startedPlain = listInModel(plainM).plain && Math.abs(plain.textLeft - 120) < 1 && plain.textAlign === 'start';

  // ── Center centres the paragraph and Left puts it back ───────────────────────────────────────
  await page.getByRole('button', { name: 'Align centre', exact: true }).click();
  await page.waitForTimeout(120);
  let m = await L.model(ctx);
  let p = await paint(page, 0);
  const centrePressed = await pressed(page, 'Align centre');
  const centred =
    paraProps(m).alignment === 'Center' && p.textAlign === 'center' && centrePressed === 'true'
    && Math.abs(p.textCenter - 0.5) < 0.02 && p.textLeft > plain.textLeft + 100;
  await page.getByRole('button', { name: 'Align left', exact: true }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const back = await paint(page, 0);
  const leftPressed = await pressed(page, 'Align left');
  const uncentred =
    paraProps(m).alignment === 'Left' && back.textAlign === 'left' && leftPressed === 'true'
    && Math.abs(back.textLeft - plain.textLeft) < 0.5 && Math.abs(back.textCenter - 0.5) > 0.1;
  check(
    'Center centres the paragraph and Left puts it back',
    startedPlain && centred && uncentred,
    JSON.stringify({ startedPlain, plain, p, back, centrePressed, leftPressed }),
  );

  // Right and Justify act too (not in the manifest): the four alignments are real properties.
  await page.getByRole('button', { name: 'Align right', exact: true }).click();
  await page.waitForTimeout(120);
  const rightM = await L.model(ctx);
  const rightP = await paint(page, 0);
  await page.getByRole('button', { name: 'Justify', exact: true }).click();
  await page.waitForTimeout(120);
  const justM = await L.model(ctx);
  const justP = await paint(page, 0);
  const justifyPressed = await pressed(page, 'Justify');
  await page.getByRole('button', { name: 'Align left', exact: true }).click();
  await page.waitForTimeout(120);
  check(
    'Align right and Justify set their alignment, and the buttons show the one at the caret',
    paraProps(rightM).alignment === 'Right' && rightP.textAlign === 'right' && Math.abs(rightP.textCenter - 0.5) > 0.1
      && paraProps(justM).alignment === 'Both' && justP.textAlign === 'justify' && justifyPressed === 'true',
    JSON.stringify({ rightP, justP, justifyPressed }),
  );

  // ── Bullets: a bulleted list, and the page shows the bullet ───────────────────────────────────
  await page.getByRole('button', { name: 'Bullets', exact: true }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const bulletM = listInModel(m);
  p = await paint(page, 0);
  const bulletsPressed = await pressed(page, 'Bullets');
  // The text sits one list indent (0.5" = 48 px) in from where it was, the marker in the gutter.
  const bulleted =
    !bulletM.plain && bulletM.ilvl === 0 && bulletM.fmt === 'bullet' && bulletM.text === '\u2022' && bulletM.nums >= 1
    && p.list === 'bullet' && p.level === '0' && p.marker === '\u2022' && p.before === quoted('\u2022')
    && Math.abs(p.textLeft - plain.textLeft - 48) < 1.5 && bulletsPressed === 'true'
    && L.bodyParas(m)[0] === SENTENCE;
  check(
    'Bullets turns the paragraph into a bulleted list and the page shows the bullet',
    bulleted,
    JSON.stringify({ bulletM, p, bulletsPressed }),
  );

  // Bullets is a toggle (not in the manifest): pressed on a bullet item, it takes the list off.
  await page.getByRole('button', { name: 'Bullets', exact: true }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const toggled = await paint(page, 0);
  const bulletsOff = await pressed(page, 'Bullets');
  check(
    'Bullets pressed on a bullet item takes the list off again',
    listInModel(m).plain && toggled.marker === null && Math.abs(toggled.textLeft - plain.textLeft) < 0.5 && bulletsOff === 'false',
    JSON.stringify({ list: listInModel(m), toggled, bulletsOff }),
  );

  // ── Numbering: a numbered list, and the page shows its number ─────────────────────────────────
  await page.getByRole('button', { name: 'Numbering', exact: true }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const numberM = listInModel(m);
  p = await paint(page, 0);
  const numberingPressed = await pressed(page, 'Numbering');
  const bulletsClear = await pressed(page, 'Bullets');
  const numbered =
    !numberM.plain && numberM.ilvl === 0 && numberM.fmt === 'decimal' && numberM.text === '%1.' && numberM.numId !== bulletM.numId
    && p.list === 'number' && p.marker === '1.' && p.before === quoted('1.')
    && Math.abs(p.textLeft - plain.textLeft - 48) < 1.5 && numberingPressed === 'true' && bulletsClear === 'false';
  check(
    'Numbering turns the paragraph into a numbered list and the page shows its number',
    numbered,
    JSON.stringify({ numberM, p, numberingPressed, bulletsClear }),
  );

  // Enter inside a list makes the next list item (not in the manifest): the new paragraph is a
  // numbered item too, and its number follows the first — the page shows "2.".
  await L.press(page, 'End');
  await L.press(page, 'Enter');
  await L.type(page, SECOND);
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const secondM = listInModel(m, 1);
  const secondP = await paint(page, 1);
  const itemsFollowed =
    L.bodyParas(m).slice(0, 2).join('|') === `${SENTENCE}|${SECOND}`
    && !secondM.plain && secondM.numId === numberM.numId && secondM.ilvl === 0
    && secondP.marker === '2.' && secondP.before === quoted('2.')
    && Math.abs(secondP.textLeft - p.textLeft) < 1;
  check('Enter inside a list makes the next list paragraph, and the page shows its number', itemsFollowed, JSON.stringify({ secondM, secondP }));

  // Enter on an empty list item ends the list (as in Word — not in the manifest): the item
  // shows its number, then the second Enter leaves a plain paragraph in its place.
  await L.press(page, 'End');
  await L.press(page, 'Enter');
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const thirdM = listInModel(m, 2);
  const thirdP = await paint(page, 2);
  await L.press(page, 'Enter');
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const afterEmptyEnter = listInModel(m, 2);
  const endedP = await paint(page, 2);
  check(
    'Enter on an empty list item ends the list: the paragraph stays, plain, without a marker',
    !thirdM.plain && thirdP.marker === '3.' && afterEmptyEnter.plain && endedP.marker === null
      && L.bodyParas(m).length === 3 && L.bodyParas(m)[2] === '',
    JSON.stringify({ thirdM, thirdP, afterEmptyEnter, endedP }),
  );

  // ── Increase indent moves the paragraph right and Decrease indent puts it back ────────────────
  // A plain paragraph takes half an inch per click.
  await L.type(page, 'Indent me');
  await page.waitForTimeout(120);
  const beforeIndent = await paint(page, 2);
  await page.getByRole('button', { name: 'Increase indent', exact: true }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const afterIncrease = await paint(page, 2);
  const increased = paraProps(m, 2).indent_left === 720 && afterIncrease.textLeft - beforeIndent.textLeft;
  await page.getByRole('button', { name: 'Decrease indent', exact: true }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const afterDecrease = await paint(page, 2);
  const decreased = !paraProps(m, 2).indent_left && Math.abs(afterDecrease.textLeft - beforeIndent.textLeft) < 0.5;
  check(
    'Increase indent moves the paragraph right and Decrease indent puts it back',
    afterEmptyEnter.plain && increased > 47 && increased < 49 && decreased,
    JSON.stringify({ afterEmptyEnter, beforeIndent, afterIncrease, increased, afterDecrease }),
  );

  // Inside a list the indent is the level (not in the manifest): one level deeper, the marker's
  // look and the text follow; Decrease puts it back.
  await page.getByRole('button', { name: 'Bullets', exact: true }).click();
  await page.waitForTimeout(120);
  const bullet0 = await paint(page, 2);
  await page.getByRole('button', { name: 'Increase indent', exact: true }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const bullet1 = await paint(page, 2);
  await page.getByRole('button', { name: 'Decrease indent', exact: true }).click();
  await page.waitForTimeout(120);
  const bulletBack = await paint(page, 2);
  check(
    'Increase indent inside a list goes one level deeper: the marker changes and the text moves right; Decrease puts it back',
    paraProps(m, 2).ilvl === 1 && bullet1.level === '1' && bullet1.marker === '\u25E6' && bullet1.before === quoted('\u25E6')
      && Math.abs(bullet1.textLeft - bullet0.textLeft - 24) < 1.5
      && bulletBack.level === '0' && bulletBack.marker === '\u2022' && Math.abs(bulletBack.textLeft - bullet0.textLeft) < 0.5,
    JSON.stringify({ bullet0, bullet1, bulletBack }),
  );

  // ── switching the list off returns the paragraph to a plain paragraph without a marker ────────
  // Numbering on the bullet item: it joins the numbered list of the paragraph above it (Word
  // continues an adjacent list), so it is its third item.
  await page.getByRole('button', { name: 'Numbering', exact: true }).click();
  await page.waitForTimeout(120);
  const beforeOff = await paint(page, 2);
  await page.getByRole('button', { name: 'No list', exact: true }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const off = await paint(page, 2);
  const offM = listInModel(m, 2);
  const noList =
    offM.plain && paraProps(m, 2).num_id === null && off.marker === null && off.list === null && (off.before === 'none' || off.before === '""')
    && Math.abs(off.textLeft - beforeIndent.textLeft) < 0.5 && L.bodyParas(m)[2] === 'Indent me'
    && (await pressed(page, 'Numbering')) === 'false';
  check(
    'switching the list off returns the paragraph to a plain paragraph without a marker',
    beforeOff.marker === '3.' && noList,
    JSON.stringify({ beforeOff, off, offM }),
  );

  // Undo brings the list (and its marker) back (not in the manifest): Ctrl+Z, then Redo takes
  // it off again.
  await L.press(page, 'Control+Z');
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const undone = await paint(page, 2);
  await L.press(page, 'Control+Shift+Z');
  await page.waitForTimeout(120);
  const redone = await paint(page, 2);
  await L.press(page, 'Control+Z');
  await page.waitForTimeout(120);
  const undoneAgain = await paint(page, 2);
  check(
    'Undo brings the list back with its marker, and Redo takes it off again',
    !listInModel(m, 2).plain && undone.marker === '3.' && undone.before === quoted('3.')
      && redone.marker === null && redone.before === 'none' && undoneAgain.marker === '3.',
    JSON.stringify({ list: listInModel(m, 2), undone, redone, undoneAgain }),
  );

  // ── the list survives Save → reopen (not in the manifest) ─────────────────────────────────────
  // The definition the engine created rides in the file's numbering part: the reopened document
  // is the same list, markers and all.
  const saved = await L.saveAndReopen(ctx, 'para-list.docx');
  m = await L.model(ctx);
  const reopened0 = listInModel(m, 0);
  const reopened2 = listInModel(m, 2);
  const reopenedP0 = await paint(page, 0);
  const reopenedP2 = await paint(page, 2);
  // The file itself: a numbering part carrying the definition the engine created, and every
  // list paragraph pointing at it.
  const numberingXml = L.zipEntry(saved, 'word/numbering.xml');
  const documentXml = L.zipEntry(saved, 'word/document.xml');
  const inFile =
    L.zipEntryNames(saved).includes('word/numbering.xml')
    && /<w:abstractNum w:abstractNumId="2">/.test(numberingXml || '')
    && /<w:lvl w:ilvl="0"><w:numFmt w:val="decimal"\/><w:lvlText w:val="%1."\/>/.test(numberingXml || '')
    && /<w:num w:numId="2"><w:abstractNumId w:val="2"\/>/.test(numberingXml || '')
    && (documentXml || '').match(/<w:numPr><w:ilvl w:val="0"\/><w:numId w:val="2"\/><\/w:numPr>/g)?.length === 3
    && /<w:jc w:val="left"\/>/.test(documentXml || '');
  check(
    'the list survives Save and reopen: the definition is in the file and the markers come back',
    inFile && !reopened0.plain && reopened0.fmt === 'decimal' && !reopened2.plain && reopened2.fmt === 'decimal'
      && reopenedP0.marker === '1.' && reopenedP2.marker === '3.' && reopenedP2.before === quoted('3.')
      && L.bodyParas(m).slice(0, 3).join('|') === `${SENTENCE}|${SECOND}|Indent me`,
    JSON.stringify({ inFile, reopened0, reopened2, reopenedP0, reopenedP2, texts: L.bodyParas(m) }),
  );
});

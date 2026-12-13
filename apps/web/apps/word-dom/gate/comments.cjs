// Flow "comments" — Review tab: the comments of the document in a margin beside the page,
// a Comments switch that shows and hides that margin, New comment on a selection, and the
// Spell check switch. Every check measures the DOM (where a card is on screen, what the page
// says) and the model (wo_model, the saved file's XML) — never a status string.
//
// The fixture (rich-fixture.docx) carries two comments: id 1 on paragraph 0 ("Rewrite this
// opening."), id 2 on paragraph 7 ("Tighten this sentence.").
const L = require('./lib.cjs');

// An element's box on screen (CSS px, from the window's top-left).
const box = (page, selector) =>
  page.$eval(selector, (e) => {
    const r = e.getBoundingClientRect();
    return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, width: r.width, height: r.height };
  });

// The comment cards the margin shows now.
const cards = (page) =>
  page.$$eval('#comments-margin .comment-card', (els) =>
    els.map((e) => {
      const r = e.getBoundingClientRect();
      return {
        id: e.getAttribute('data-comment'),
        block: e.getAttribute('data-block'),
        text: e.querySelector('.ctext').textContent,
        author: e.getAttribute('aria-label'),
        left: r.left,
        top: r.top,
        bottom: r.bottom,
        width: r.width,
      };
    }),
  );

// A card sits beside a paragraph: right of the page, on the paragraph's lines.
const beside = (card, para, page) =>
  !!card &&
  !!para &&
  card.left >= page.right &&
  card.width > 100 &&
  card.top < para.bottom &&
  card.bottom > para.top;

// Where a comment's range is in a paragraph, from the model's marker runs: the characters
// between its Start and its End marker.
function anchoredText(block, id) {
  let pos = 0;
  let start = null;
  let end = null;
  for (const r of block.runs) {
    const a = r.comment_anchor;
    if (a && a.Start === id) start = pos;
    if (a && a.End === id) end = pos;
    pos += [...r.text].length;
  }
  const text = block.runs.map((r) => r.text).join('');
  return start === null || end === null ? null : [...text].slice(start, end).join('');
}

const anchorsOf = (block, id) =>
  block.runs.filter((r) => r.comment_anchor && Object.values(r.comment_anchor)[0] === id).length;

async function flow(ctx, check) {
  const { page } = ctx;
  await page.waitForTimeout(200);
  let m = await L.model(ctx);

  // ── the fixture's comments, in the margin beside their paragraphs ──────────────────────────────
  const shown = await cards(page);
  const pageBox = await box(page, '.page');
  const p0 = await box(page, '.page > [data-block="0"]');
  const p7 = await box(page, '.page > [data-block="7"]');
  const c1 = shown.find((c) => c.id === '1');
  const c2 = shown.find((c) => c.id === '2');
  const fixtureComments = m.comments.filter((c) => c.id === '1' || c.id === '2');
  check(
    "a paragraph that carries a comment shows the comment's text in the margin beside it (rich-fixture.docx)",
    m.comments.length === 2 &&
      fixtureComments.length === 2 &&
      shown.length === 2 &&
      beside(c1, p0, pageBox) &&
      beside(c2, p7, pageBox) &&
      c1.text === fixtureComments.find((c) => c.id === '1').text &&
      c2.text === fixtureComments.find((c) => c.id === '2').text &&
      c1.block === '0' &&
      c2.block === '7' &&
      c1.text.length > 0 &&
      c2.text.length > 0,
    JSON.stringify({
      comments: m.comments.map((c) => [c.id, c.text]),
      cards: shown.map((c) => [c.id, c.block, c.text, Math.round(c.left), Math.round(c.top)]),
      page: [Math.round(pageBox.left), Math.round(pageBox.right)],
      p0: [Math.round(p0.top), Math.round(p0.bottom)],
      p7: [Math.round(p7.top), Math.round(p7.bottom)],
    }),
  );

  // ── the Review tab and its Comments switch ─────────────────────────────────────────────────────
  const reviewTab = page.getByRole('button', { name: 'Review', exact: true });
  await reviewTab.click();
  const panelShown = await page.$eval('#panel-review', (e) => e.getClientRects().length > 0);
  const marginBefore = await box(page, '#comments-margin');
  const toggle = page.getByRole('switch', { name: 'Comments', exact: true });
  const on0 = await toggle.getAttribute('aria-checked');
  await toggle.click();
  const off = await toggle.getAttribute('aria-checked');
  const marginHidden = await box(page, '#comments-margin');
  const cardsHidden = (await cards(page)).filter((c) => c.width > 0).length;
  await toggle.click();
  const on1 = await toggle.getAttribute('aria-checked');
  const marginBack = await box(page, '#comments-margin');
  const cardsBack = (await cards(page)).filter((c) => c.width > 0).length;
  check(
    'the Review tab has a Comments switch that shows and hides the comment margin',
    panelShown &&
      on0 === 'true' &&
      off === 'false' &&
      on1 === 'true' &&
      marginBefore.width > 100 &&
      marginHidden.width === 0 &&
      marginHidden.height === 0 &&
      cardsHidden === 0 &&
      marginBack.width > 100 &&
      cardsBack === 2,
    JSON.stringify({ panelShown, on0, off, on1, marginBefore, marginHidden, cardsHidden, marginBack, cardsBack }),
  );

  // ── New comment on a selection ─────────────────────────────────────────────────────────────────
  // "The rich fixture carries the states the parity sweep measures:" — select from "rich" to
  // the end of the line, then Review › New comment, type, Post (Enter).
  await L.placeCaret(page, 4, 4);
  await L.press(page, 'Shift+End');
  const selected = (await L.domSel(page)).text;
  await page.getByRole('button', { name: 'New comment', exact: true }).click();
  const boxOpen = await page.$eval('#comment-text', (e) => e.getClientRects().length > 0 && document.activeElement === e);
  const boxTop = await box(page, '#comment-text');
  await page.fill('#comment-text', 'Check this list.');
  await L.press(page, 'Enter');
  m = await L.model(ctx);
  const added = m.comments.find((c) => c.text === 'Check this list.');
  const anchored = added ? anchoredText(m.blocks[4], added.id) : null;
  const hl = await page.$$eval('.page > [data-block="4"] span.comment-hl', (els) => els.map((e) => e.textContent).join(''));
  const after = (await cards(page)).find((c) => c.id === (added && added.id));
  const p4 = await box(page, '.page > [data-block="4"]');
  const boxClosed = !(await page.$eval('#comment-text', (e) => e.getClientRects().length > 0));
  const selAfter = await L.domSel(page);
  check(
    'New comment on a selection adds a comment with the typed text beside that selection',
    boxOpen &&
      boxClosed &&
      !!added &&
      added.author.length > 0 &&
      m.comments.length === 3 &&
      selected === 'rich fixture carries the states the parity sweep measures:' &&
      anchored === selected &&
      anchorsOf(m.blocks[4], added.id) === 3 &&
      L.bodyParas(m)[4] === 'The rich fixture carries the states the parity sweep measures:' &&
      hl === selected &&
      beside(after, p4, pageBox) &&
      after.text === 'Check this list.' &&
      after.block === '4' &&
      !selAfter.collapsed &&
      selAfter.text === selected &&
      boxTop.top >= 100,
    JSON.stringify({
      boxOpen,
      boxClosed,
      added,
      comments: m.comments.length,
      selected,
      anchored,
      hl,
      card: after && [after.text, after.block, Math.round(after.left), Math.round(after.top)],
      p4: [Math.round(p4.top), Math.round(p4.bottom)],
      pageRight: Math.round(pageBox.right),
      selAfter: selAfter.text,
    }),
  );

  // Extra (not in the manifest): the new comment is ONE edit — Undo takes the card, the
  // anchors and the entry back; Redo puts them all back.
  await L.press(page, 'Control+z');
  const mUndo = await L.model(ctx);
  const cardsUndo = (await cards(page)).length;
  const hlUndo = await page.$$eval('.page > [data-block="4"] span.comment-hl', (els) => els.length);
  await L.press(page, 'Control+Shift+z');
  const mRedo = await L.model(ctx);
  const cardsRedo = (await cards(page)).map((c) => c.text);
  const hlRedo = await page.$$eval('.page > [data-block="4"] span.comment-hl', (els) => els.map((e) => e.textContent).join(''));
  check(
    'Undo takes the new comment back in one step and Redo brings it back',
    mUndo.comments.length === 2 &&
      anchorsOf(mUndo.blocks[4], added && added.id) === 0 &&
      cardsUndo === 2 &&
      hlUndo === 0 &&
      L.bodyParas(mUndo)[4] === L.bodyParas(m)[4] &&
      mRedo.comments.length === 3 &&
      anchorsOf(mRedo.blocks[4], added && added.id) === 3 &&
      cardsRedo.includes('Check this list.') &&
      hlRedo === selected,
    JSON.stringify({
      undo: [mUndo.comments.length, cardsUndo, hlUndo],
      redo: [mRedo.comments.length, cardsRedo, hlRedo],
    }),
  );

  // Extra (not in the manifest): Escape discards a comment being typed — nothing lands.
  await L.placeCaret(page, 2, 0);
  await L.press(page, 'Shift+End');
  await page.keyboard.press('Control+Alt+m');
  const shortcutOpen = await page.$eval('#comment-text', (e) => e.getClientRects().length > 0);
  await page.fill('#comment-text', 'never posted');
  await L.press(page, 'Escape');
  const mDiscard = await L.model(ctx);
  check(
    'Ctrl+Alt+M opens the New comment box and Escape discards it',
    shortcutOpen && mDiscard.comments.length === 3 && !(await page.$eval('#comment-text', (e) => e.getClientRects().length > 0)),
    JSON.stringify({ shortcutOpen, comments: mDiscard.comments.length }),
  );

  // ── Save and reopen ─────────────────────────────────────────────────────────────────────────────
  const saved = await L.saveAndReopen(ctx, 'comments-save.docx');
  await page.waitForTimeout(200);
  const commentsXml = L.zipEntry(saved, 'word/comments.xml');
  const documentXml = L.zipEntry(saved, 'word/document.xml');
  const m2 = await L.model(ctx);
  const reopened = m2.comments.find((c) => c.text === 'Check this list.');
  const inXml =
    !!reopened &&
    documentXml.includes(`<w:commentRangeStart w:id="${reopened.id}"/>`) &&
    documentXml.includes(`<w:commentRangeEnd w:id="${reopened.id}"/>`) &&
    documentXml.includes(`<w:commentReference w:id="${reopened.id}"/>`);
  const cardsReopened = await cards(page);
  const reopenedCard = cardsReopened.find((c) => c.text === 'Check this list.');
  const p4b = await box(page, '.page > [data-block="4"]');
  const pageBox2 = await box(page, '.page');
  check(
    'the new comment survives Save and reopening the downloaded document',
    !!reopened &&
      reopened.author === added.author &&
      commentsXml.includes('Check this list.') &&
      commentsXml.includes(`w:id="${reopened.id}"`) &&
      inXml &&
      m2.comments.length === 3 &&
      anchorsOf(m2.blocks[4], reopened.id) === 3 &&
      anchoredText(m2.blocks[4], reopened.id) === selected &&
      cardsReopened.length === 3 &&
      !!reopenedCard &&
      reopenedCard.id === reopened.id &&
      beside(reopenedCard, p4b, pageBox2),
    JSON.stringify({
      reopened,
      comments: m2.comments.map((c) => [c.id, c.text]),
      inXml,
      commentsXml: commentsXml && commentsXml.includes('Check this list.'),
      cards: cardsReopened.map((c) => [c.id, c.text]),
    }),
  );

  // ── the Spell check switch ──────────────────────────────────────────────────────────────────────
  await reviewTab.click();
  const spell = page.getByRole('switch', { name: 'Spell check', exact: true });
  const def = await spell.getAttribute('aria-checked');
  const attr0 = await page.$eval('.page', (e) => e.getAttribute('spellcheck'));
  await spell.click();
  const sOff = await spell.getAttribute('aria-checked');
  const attr1 = await page.$eval('.page', (e) => e.getAttribute('spellcheck'));
  await spell.click();
  const sOn = await spell.getAttribute('aria-checked');
  const attr2 = await page.$eval('.page', (e) => e.getAttribute('spellcheck'));
  check(
    "the Review tab has a Spell check switch, on by default, that turns the browser's spell marking of the document area on and off",
    def === 'true' && attr0 === 'true' && sOff === 'false' && attr1 === 'false' && sOn === 'true' && attr2 === 'true',
    JSON.stringify({ def, attr0, sOff, attr1, sOn, attr2 }),
  );
}

L.run('comments', '?doc=rich-fixture.docx', flow);

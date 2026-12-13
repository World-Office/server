// Flow "breaks" — Insert › Page break and Ctrl+Enter (AGENTS.md done gate): a page break at the
// caret starts the text after it on a NEW PAGE, Undo takes it back, and the break survives Save
// and reopening. Every check measures the document (the model, the file Save produces) and the
// DOM — where a block sits on screen, and in which `.page` element — never a status string.
//
// A "page" here is a `.page` element: the one a block sits in is its nearest `.page` ancestor.
// Two blocks are on different pages when those elements differ, and the pages are stacked when
// the lower one begins where the upper one ends.
const fs = require('fs');
const path = require('path');
const L = require('./lib.cjs');

const BR = '\f';
const text = (m, i) => L.paraText(m.blocks[i]);
const insertTab = (page) => page.locator('.tabs .tab', { hasText: /^Insert$/ });

// What the page shows for block `block`: its text, the `.page` element it sits in (its number
// among the pages that hold the document's blocks, 1-based) and where both are on screen.
const shown = (page, block) =>
  page.evaluate((block) => {
    const el = document.querySelector(`.page > [data-block="${block}"]`);
    if (!el) return { there: false };
    const pg = el.closest('.page');
    if (!pg) return { there: true, page: null };
    const holding = [...new Set([...document.querySelectorAll('.page > [data-block]')].map((e) => e.closest('.page')))];
    const r = el.getBoundingClientRect();
    const pr = pg.getBoundingClientRect();
    const cs = getComputedStyle(pg);
    return {
      there: true,
      text: el.textContent.replace(/\u200B/g, ''),
      page: holding.indexOf(pg) + 1,
      top: r.top,
      bottom: r.bottom,
      left: r.left,
      // The page's content box starts inside its top padding (the text margin).
      contentTop: pr.top + parseFloat(cs.paddingTop),
      bottomOfPage: pr.bottom,
      width: pr.width,
      height: pr.height,
      paper: cs.backgroundColor,
      padding: parseFloat(cs.paddingTop),
    };
  }, block);

// The document's pages, in order: how many `.page` elements hold the blocks, and whether they
// are stacked — each one beginning no higher than the one before ends.
const pages = (page) =>
  page.evaluate(() => {
    const els = [...document.querySelectorAll('.page > [data-block]')].map((e) => e.closest('.page'));
    const unique = [...new Set(els)];
    const boxes = unique.map((p) => p.getBoundingClientRect());
    return {
      count: unique.length,
      stacked: boxes.every((b, i) => i === 0 || b.top >= boxes[i - 1].bottom - 1),
      first: boxes[0] ? { top: boxes[0].top, width: boxes[0].width, height: boxes[0].height } : null,
      // The break is a place on the page, never a character in it.
      noBreakChars: ![...document.querySelectorAll('.page > [data-block]')].some((e) => e.textContent.includes('\f')),
    };
  });

// `a` starts on a new page after `b`: another `.page` element, stacked below it, with `a` at
// the top of that page's text area.
const onNewPageAfter = (a, b) =>
  !!a.there && !!b.there && !!a.page && !!b.page && a.page !== b.page
  && a.bottomOfPage !== b.bottomOfPage && a.contentTop >= b.bottomOfPage - 1
  && a.top >= a.contentTop - 1 && a.top <= a.contentTop + 60;

// `a` follows `b` on the same page, the way lines follow one another.
const rightBelow = (a, b) =>
  !!a.there && !!b.there && a.page === b.page && a.top >= b.bottom - 1 && a.top - b.bottom < 60;

const sameBlocks = (a, b) => JSON.stringify(a.blocks) === JSON.stringify(b.blocks);

// The same document as text: every paragraph's text in order, and every table cell's.
// (After a paragraph was joined and split again by Enter's own ops, the engine may keep the
// text in two runs where there was one — the same text and the same look, so this is what
// those checks compare.)
const sameText = (a, b) =>
  a.blocks.length === b.blocks.length && JSON.stringify(L.bodyParas(a)) === JSON.stringify(L.bodyParas(b))
  && a.blocks.every((blk, i) => blk.kind !== 'table' || JSON.stringify(blk.rows.map((r, ri) => r.cells.map((c, ci) => L.cellParas(a, i, ri, ci)))) === JSON.stringify(b.blocks[i].rows.map((r, ri) => r.cells.map((c, ci) => L.cellParas(b, i, ri, ci)))));

// Every element that shows `block` — one, or two when a page break splits the paragraph
// across pages — with its text, the page it is on and where it starts on screen.
const partsOf = (page, block) =>
  page.evaluate((block) => {
    const holding = [...new Set([...document.querySelectorAll('.page > [data-block]')].map((e) => e.closest('.page')))];
    return [...document.querySelectorAll(`.page > [data-block="${block}"]`)].map((e) => ({
      text: e.textContent.replace(/\u200B/g, ''),
      page: holding.indexOf(e.closest('.page')) + 1,
      top: Math.round(e.getBoundingClientRect().top),
    }));
  }, block);

L.run('breaks', '?doc=demo.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);
  const before = await L.model(ctx);
  // demo.docx ships a page break: block 11 is a paragraph holding only the break, and "Seite
  // zwei" (block 12) is the first paragraph after it. Block 13 is the long plain paragraph
  // ("Die Überschrift oben beginnt eine neue Seite …") — the caret goes into it.
  const OWN = 11;
  const AT = 13;
  const atText = text(before, AT);
  const LAST = before.blocks.length - 1;
  const CUT = atText.indexOf('neue Seite') + 'neue'.length;
  const head = atText.slice(0, CUT);
  const tail = atText.slice(CUT);

  // Extra (not in the manifest): the break the file ships with puts what follows it on a
  // second page — the same rendering an inserted break gets.
  const own = await shown(page, OWN);
  const afterOwn = await shown(page, OWN + 1);
  const opened = await pages(page);
  check(
    'the page break demo.docx ships with puts the text after it on a second page',
    text(before, OWN) === BR && opened.count === 2 && opened.stacked && opened.noBreakChars
      && own.text === '' && own.page === 1 && onNewPageAfter(afterOwn, own) && Math.round(opened.first.width) === 794 && opened.first.height >= 1122,
    JSON.stringify({ own, afterOwn, opened }),
  );

  // ── the Insert tab: a Page break button ─────────────────────────────────────────────────────
  await L.placeCaret(page, AT, CUT);
  await page.waitForTimeout(100);
  await insertTab(page).click();
  await page.waitForTimeout(100);
  const btn = await page.evaluate(() => {
    const g = [...document.querySelectorAll('[role="group"]')].find((e) => e.getAttribute('aria-label') === 'Pages');
    const b = g && g.querySelector('button[aria-label="Page break"]');
    if (!b) {
      return { there: false, groups: [...document.querySelectorAll('#panel-insert [role="group"]')].map((e) => e.getAttribute('aria-label')) };
    }
    const svg = b.querySelector('svg');
    const r = svg ? svg.getBoundingClientRect() : null;
    const br = b.getBoundingClientRect();
    const gr = g.getBoundingClientRect();
    const panel = g.parentElement.getBoundingClientRect();
    return {
      there: true,
      visible: b.getClientRects().length > 0 && br.width > 0 && br.height > 0,
      icon: r ? [Math.round(r.width), Math.round(r.height)] : null,
      currentColor: svg ? svg.outerHTML.includes('currentColor') : false,
      label: (b.querySelector('.lbl') || b).textContent.trim(),
      caption: (g.querySelector('.caption') || g).textContent.trim(),
      insidePanel: gr.right <= panel.right + 1,
      insideWindow: br.right <= innerWidth && br.left >= 0,
      keepsTheOthers: ['Table', 'Picture'].every((n) => !!document.querySelector(`#panel-insert button[aria-label="${n}"]`)),
    };
  });
  await page.getByRole('button', { name: 'Page break', exact: true }).click();
  await page.waitForTimeout(150);
  let m = await L.model(ctx);
  const caretAfterButton = await L.call(ctx, 'wo_caret');
  const fromButton = await shown(page, AT + 1);
  const breaksByButton = m.blocks.length === before.blocks.length + 1 && text(m, AT) === `${head}${BR}` && text(m, AT + 1) === tail
    && L.bodyParas(m).slice(AT + 2).join('\n') === L.bodyParas(before).slice(AT + 1).join('\n')
    && caretAfterButton === `${AT + 1}:0` && onNewPageAfter(fromButton, own);
  // Undo takes the button's break back, then the keyboard does the same at the same caret.
  await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const undoneButton = sameBlocks(m, before);
  await L.placeCaret(page, AT, CUT);
  await page.waitForTimeout(100);
  await L.press(page, 'Control+Enter');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const byKey = m.blocks.length === before.blocks.length + 1 && text(m, AT) === `${head}${BR}` && text(m, AT + 1) === tail
    && L.bodyParas(m).slice(AT + 2).join('\n') === L.bodyParas(before).slice(AT + 1).join('\n')
    && (await L.call(ctx, 'wo_caret')) === `${AT + 1}:0`;
  check(
    'the Insert tab has a Page break button, and Ctrl+Enter does the same',
    btn.there && btn.visible && btn.icon && btn.icon[0] >= 16 && btn.icon[0] <= 20 && btn.icon[1] >= 16 && btn.icon[1] <= 20
      && btn.currentColor && btn.label === 'Page break' && btn.caption === 'Pages' && btn.insidePanel && btn.insideWindow && btn.keepsTheOthers
      && breaksByButton && undoneButton && byKey,
    JSON.stringify({ btn, caretAfterButton, fromButton, breaksByButton, undoneButton, byKey, para: text(m, AT).slice(-12), next: text(m, AT + 1).slice(0, 12) }),
  );

  // ── the text after the break starts on a new page ────────────────────────────────────────────
  const headShown = await shown(page, AT);
  const tailShown = await shown(page, AT + 1);
  const lastShown = await shown(page, LAST + 1);
  const now = await pages(page);
  check(
    'a page break at the caret starts the text after it on a new page',
    tailShown.there && tailShown.text === tail && headShown.text === head && lastShown.text === text(before, LAST)
      && onNewPageAfter(tailShown, headShown) && tailShown.left >= headShown.left - 1 && tailShown.left <= headShown.left + 1
      && rightBelow(lastShown, tailShown) && now.count === 3 && now.stacked && now.noBreakChars,
    JSON.stringify({ headShown, tailShown, lastShown, now }),
  );

  // ── Undo removes the break and the text moves back ───────────────────────────────────────────
  await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const back = await shown(page, AT);
  const lastBack = await shown(page, LAST);
  const caretBack = await L.call(ctx, 'wo_caret');
  const again = await pages(page);
  check(
    'Undo removes the page break and the text moves back',
    sameBlocks(m, before) && !text(m, AT).includes(BR) && back.text === atText && rightBelow(lastBack, back) && caretBack === `${AT}:${CUT}`
      && again.count === 2 && again.stacked,
    JSON.stringify({ sameBlocks: sameBlocks(m, before), para: text(m, AT) === atText, back: back.page, lastBack: lastBack.page, caretBack, again }),
  );
  // Extra (not in the manifest): Redo brings the page break back, and the caret with it.
  await L.press(page, 'Control+Shift+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const redone = m.blocks.length === before.blocks.length + 1 && text(m, AT) === `${head}${BR}` && text(m, AT + 1) === tail
    && onNewPageAfter(await shown(page, AT + 1), await shown(page, AT));
  check('Redo brings the page break back onto the page', redone, JSON.stringify({ redone, blocks: m.blocks.length }));

  // Extra (not in the manifest): a page break at the END of the document gets an empty
  // paragraph after it, on the new page, where the caret lands — Word always leaves one to
  // type in — and Undo takes what was typed, the paragraph and the break back.
  await L.press(page, 'Control+z'); // back to the unbroken document
  await page.waitForTimeout(150);
  await L.placeCaret(page, LAST, text(before, LAST).length);
  await page.waitForTimeout(100);
  await L.press(page, 'Control+Enter');
  await page.waitForTimeout(150);
  const TYPED = 'Dritte Seite';
  await L.type(page, TYPED);
  m = await L.model(ctx);
  const endBlock = m.blocks.length - 1;
  const endShown = await shown(page, endBlock);
  const atEnd = m.blocks.length === before.blocks.length + 1 && text(m, LAST) === `${text(before, LAST)}${BR}` && text(m, endBlock) === TYPED
    && (await L.call(ctx, 'wo_caret')) === `${endBlock}:${TYPED.length}` && onNewPageAfter(endShown, await shown(page, LAST));
  for (let i = 0; i < TYPED.length + 2; i++) await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const endUndone = sameBlocks(m, before) && (await pages(page)).count === 2;
  check('a page break at the end of the document gets an empty paragraph after it, where the caret lands', atEnd && endUndone, JSON.stringify({ atEnd, endUndone, endShown, caret: await L.call(ctx, 'wo_caret') }));

  // Extra (not in the manifest): Delete before a page break removes it, and the paragraph
  // after it stays whole, on the same page again.
  await L.placeCaret(page, LAST, text(before, LAST).length);
  await L.press(page, 'Control+Enter');
  await page.waitForTimeout(150);
  await L.placeCaret(page, LAST, text(before, LAST).length);
  await page.waitForTimeout(100);
  await L.press(page, 'Delete');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const afterDelete = await shown(page, LAST + 1);
  const deleted = m.blocks.length === before.blocks.length + 1 && text(m, LAST) === text(before, LAST) && text(m, LAST + 1) === ''
    && afterDelete.page === (await shown(page, LAST)).page;
  check('Delete before a page break removes it', deleted, JSON.stringify({ deleted, para: text(m, LAST), blocks: m.blocks.length }));
  // Back to the document as opened: the empty paragraph, the break (undone above) and its
  // deletion are three history steps.
  for (let i = 0; i < 3; i++) await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  check('the document is as it was opened, after the break was taken back', sameBlocks(m, before), JSON.stringify({ blocks: m.blocks.length }));

  // Extra (not in the manifest): a table cell has no page break — the document is untouched
  // and the caret stays in the cell.
  const T = 10;
  const cellText = L.cellParas(m, T, 0, 0)[0];
  await L.placeCaret(page, 0, 2, [T, 0, 0]);
  await page.waitForTimeout(100);
  await L.press(page, 'Control+Enter');
  await page.waitForTimeout(150);
  const m2 = await L.model(ctx);
  const inCell = sameBlocks(m2, m) && L.cellParas(m2, T, 0, 0)[0] === cellText && (await L.call(ctx, 'wo_caret')) === `${T}:0:0:0:2`;
  check('a page break cannot go inside a table cell', inCell, JSON.stringify({ inCell, caret: await L.call(ctx, 'wo_caret') }));

  // Extra (not in the manifest): Backspace at the start of the paragraph after the break
  // joins it onto the one before — the page break stays, inside the paragraph now, and the
  // text after it stays on the new page, with the caret: what is typed lands there. Delete
  // before that break leaves one paragraph on one page.
  await L.placeCaret(page, AT, CUT);
  await page.waitForTimeout(100);
  await L.press(page, 'Control+Enter');
  await page.waitForTimeout(150);
  await L.press(page, 'Backspace');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const joined = m.blocks.length === before.blocks.length && text(m, AT) === `${head}${BR}${tail}` && (await L.call(ctx, 'wo_caret')) === `${AT}:${CUT + 1}`;
  await L.type(page, 'X');
  m = await L.model(ctx);
  const parts = await partsOf(page, AT);
  const typedThere = text(m, AT) === `${head}${BR}X${tail}` && (await L.call(ctx, 'wo_caret')) === `${AT}:${CUT + 2}`
    && parts.length === 2 && parts[0].text === head && parts[1].text === `X${tail}` && parts[1].page === parts[0].page + 1 && parts[1].top > parts[0].top;
  check('a paragraph joined onto the one before the break keeps its text on the new page, and the caret with it', joined && typedThere, JSON.stringify({ joined, typedThere, parts, caret: await L.call(ctx, 'wo_caret') }));
  await L.placeCaret(page, AT, CUT);
  await page.waitForTimeout(100);
  await L.press(page, 'Delete');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const whole = text(m, AT) === `${head}X${tail}` && rightBelow(await shown(page, LAST), await shown(page, AT)) && (await pages(page)).count === 2;
  check('Delete before a page break inside a paragraph leaves one paragraph on one page', whole, JSON.stringify({ whole, para: text(m, AT).slice(CUT - 3, CUT + 6) }));
  // Delete, the typed letter, the join, the break: four steps back to the document as opened.
  for (let i = 0; i < 4; i++) await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const backToOpened = sameText(m, before) && (await pages(page)).count === 2 && (await L.call(ctx, 'wo_caret')) === `${AT}:${CUT}`;
  check('Undo takes the joined, typed-on paragraph back to the document as opened', backToOpened, JSON.stringify({ backToOpened, caret: await L.call(ctx, 'wo_caret') }));

  // ── Save → reopen: the break is in the file and comes back ───────────────────────────────────
  const demoXml = L.zipEntry(fs.readFileSync(path.join(L.DIST, 'demo.docx')), 'word/document.xml');
  const breaksInDemo = demoXml.split('<w:br w:type="page"/>').length - 1;
  await L.placeCaret(page, AT, CUT);
  await page.waitForTimeout(100);
  await L.press(page, 'Control+Enter');
  await page.waitForTimeout(150);
  const toSave = await L.model(ctx);
  await page.getByRole('tab', { name: 'Home' }).click(); // leave the Insert tab before the download
  const saved = await L.saveAndReopen(ctx, 'breaks-saved.docx');
  await page.waitForTimeout(300);
  m = await L.model(ctx);
  const xml = L.zipEntry(saved, 'word/document.xml');
  const breaksInFile = xml ? xml.split('<w:br w:type="page"/>').length - 1 : -1;
  const reopenedHead = await shown(page, AT);
  const reopenedTail = await shown(page, AT + 1);
  const reopenedPages = await pages(page);
  check(
    'the page break survives Save and reopening the downloaded document',
    breaksInDemo === 1 && breaksInFile === 2 && text(m, AT) === `${head}${BR}` && text(m, AT + 1) === tail
      && sameBlocks(m, toSave) && text(m, OWN) === BR
      && reopenedHead.text === head && reopenedTail.text === tail && onNewPageAfter(reopenedTail, reopenedHead)
      && reopenedPages.count === 3 && reopenedPages.stacked && reopenedPages.noBreakChars,
    JSON.stringify({ breaksInDemo, breaksInFile, para: text(m, AT) === `${head}${BR}`, next: text(m, AT + 1) === tail, blocks: m.blocks.length, reopenedHead, reopenedTail, reopenedPages }),
  );
});

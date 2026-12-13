// Flow "findr" — Find and Replace (Ctrl+H) against the product demo, driving a real browser
// like the other flows. A person opens the dialog, finds "DOCX" (which the demo carries in
// body paragraphs AND in a table cell), replaces one occurrence, then replaces all and takes
// it back with one Undo. Every check asserts on the model (wo_model — the same walk the
// search itself does) and on the DOM (window.getSelection, the dialog's boxes), never on a
// status string.
const L = require('./lib.cjs');

const NEEDLE = 'DOCX';
const REPL = 'WDGX';

// Every paragraph the search walks, in document order — exactly what wo_model() shows: body
// blocks, and for a table each cell's paragraphs. `target` is the model addressing (the block
// index, or table:row:cell:para — what wo_caret prints), `where` says body/cell, to prove a
// replace reached the table cells.
const docParas = (md) => {
  const out = [];
  md.blocks.forEach((b, i) => {
    if (b.kind === 'paragraph') {
      out.push({ where: 'body', target: String(i), text: b.runs.map((r) => r.text).join('') });
    } else if (b.kind === 'table') {
      b.rows.forEach((row, r) =>
        row.cells.forEach((c, cc) =>
          c.paragraphs.forEach((p, pp) =>
            out.push({ where: 'cell', target: `${i}:${r}:${cc}:${pp}`, text: p.runs.map((r) => r.text).join('') }),
          ),
        ),
      );
    }
  });
  return out;
};

// Non-overlapping case-insensitive occurrences, the way the editor's search counts them.
const countHits = (paras, needle) => {
  const nd = needle.toLowerCase();
  let n = 0;
  for (const p of paras) {
    const t = p.text.toLowerCase();
    let i = 0;
    while (i + nd.length <= t.length) {
      if (t.slice(i, i + nd.length) === nd) {
        n++;
        i += nd.length;
      } else i++;
    }
  }
  return n;
};

// The k-th occurrence (0-based): which walked paragraph, where in it, the slice it covers
// and the text around it — everything a model-side assertion needs.
const nthHit = (paras, needle, k) => {
  const nd = needle.toLowerCase();
  let n = 0;
  for (let idx = 0; idx < paras.length; idx++) {
    const t = paras[idx].text;
    const low = t.toLowerCase();
    let i = 0;
    while (i + nd.length <= low.length) {
      if (low.slice(i, i + nd.length) === nd) {
        if (n++ === k) {
          return {
            index: idx,
            where: paras[idx].where,
            target: paras[idx].target,
            start: i,
            end: i + nd.length,
            slice: t.slice(i, i + nd.length),
            pre: t.slice(0, i),
            post: t.slice(i + nd.length),
          };
        }
        i += nd.length;
      } else i++;
    }
  }
  return null;
};

// The dialog's furniture, measured where a person sees it (a closed dialog is display:none).
const dialog = (page) =>
  page.evaluate(() => {
    const w = document.querySelector('.find-window');
    const vis = (el) => !!el && el.getClientRects().length > 0 && el.getBoundingClientRect().width > 0;
    const box = (sel) => {
      const i = document.querySelector(sel);
      return !!i && vis(i) && i.tagName === 'INPUT' && i.type === 'text';
    };
    const btn = (sel, name) => {
      const b = document.querySelector(sel);
      return !!b && vis(b) && b.textContent.trim() === name;
    };
    return {
      open: vis(w) && (w.getAttribute('role') || '') === 'dialog',
      title: vis(w) && w.textContent.includes('Find and Replace'),
      what: box('#find-what'),
      with: box('#replace-with'),
      next: btn('#find-next', 'Find next'),
      once: btn('#replace-once', 'Replace'),
      all: btn('#replace-all', 'Replace all'),
      count: vis(document.querySelector('#find-count')),
    };
  });

const countText = (page) => page.$eval('#find-count', (e) => e.textContent.trim());

L.run('findr', '?doc=demo.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);
  const original = await L.model(ctx);
  const paras0 = docParas(original);
  const total = countHits(paras0, NEEDLE);
  const first = nthHit(paras0, NEEDLE, 0);
  const second = nthHit(paras0, NEEDLE, 1);
  const third = nthHit(paras0, NEEDLE, 2);
  const inBody = countHits(paras0.filter((p) => p.where === 'body'), NEEDLE);
  const inCell = countHits(paras0.filter((p) => p.where === 'cell'), NEEDLE);

  // ── Ctrl+H opens the dialog; Escape closes it; Ctrl+F opens it again ────────────────────────
  await L.press(page, 'Control+h');
  await page.waitForTimeout(120);
  const viaCtrlH = await dialog(page);
  await L.press(page, 'Escape');
  await page.waitForTimeout(80);
  const afterEscape = await dialog(page);
  await L.press(page, 'Control+f');
  await page.waitForTimeout(120);
  const viaCtrlF = await dialog(page);
  check(
    'Ctrl+H opens a Find and Replace dialog with Find what, Replace with, Find next, Replace and Replace all',
    total >= 2 && viaCtrlH.open && viaCtrlH.title && viaCtrlH.what && viaCtrlH.with
      && viaCtrlH.next && viaCtrlH.once && viaCtrlH.all && viaCtrlH.count
      && !afterEscape.open && viaCtrlF.open && viaCtrlF.what && viaCtrlF.with,
    JSON.stringify({ viaCtrlH, afterEscape, viaCtrlF }),
  );

  // ── Find next selects the next occurrence ────────────────────────────────────────────────────
  await page.fill('#find-what', NEEDLE);
  await page.click('#find-next');
  await page.waitForTimeout(140);
  const sel1 = await L.domSel(page);
  const caret1 = await L.call(ctx, 'wo_caret'); // the selection end, in model coordinates
  const count1 = await countText(page);
  await page.click('#find-next');
  await page.waitForTimeout(140);
  const sel2 = await L.domSel(page);
  const caret2 = await L.call(ctx, 'wo_caret');
  const atEnd = (hit) => `${hit.target}:${hit.end}`; // the caret sits after the hit it picked
  check(
    'Find next selects the next occurrence of the text in the document',
    !sel1.collapsed && sel1.text === first.slice && caret1 === atEnd(first)
      && !sel2.collapsed && sel2.text === second.slice && caret2 === atEnd(second) && caret2 !== caret1
      && count1.includes(String(total)),
    JSON.stringify({ total, first: first.slice, sel1: sel1.text, caret1, second: second.slice, sel2: sel2.text, caret2, count1 }),
  );

  // ── Replace turns the found occurrence into the new text ─────────────────────────────────────
  await page.fill('#replace-with', REPL);
  await page.click('#replace-once');
  await page.waitForTimeout(180);
  const paras1 = docParas(await L.model(ctx));
  const sel3 = await L.domSel(page);
  const replacedWhere = paras1[second.index].text === second.pre + REPL + second.post;
  const untouched = paras1[first.index].text === paras0[first.index].text
    && paras1[third.index].text === paras0[third.index].text;
  const advanced = !sel3.collapsed && sel3.text === third.slice; // Replace moves on, like Word
  const modelAfterOnce = await L.model(ctx);
  check(
    'Replace replaces the selected occurrence with the new text',
    replacedWhere && untouched && advanced
      && countHits(paras1, NEEDLE) === total - 1 && countHits(paras1, REPL) === 1,
    JSON.stringify({
      replacedWhere, untouched, advanced,
      sel3: sel3.text, left: countHits(paras1, NEEDLE), repls: countHits(paras1, REPL),
    }),
  );

  // ── Replace all: every remaining occurrence, body and table cells alike, and a count ─────────
  await page.click('#replace-all');
  await page.waitForTimeout(220);
  const md = await L.model(ctx);
  const paras2 = docParas(md);
  const count2 = await countText(page);
  const cellHit = [first, second, third].find((h) => h.where === 'cell');
  const allGone = countHits(paras2, NEEDLE) === 0;
  const allReplaced = countHits(paras2, REPL) === total
    && paras2[first.index].text === first.pre + REPL + first.post
    && paras2[second.index].text === second.pre + REPL + second.post
    && paras2[third.index].text === third.pre + REPL + third.post;
  const cellsReached = !cellHit || paras2[cellHit.index].where === 'cell'
    && paras2[cellHit.index].text === cellHit.pre + REPL + cellHit.post;
  const bodiesReached = paras2.filter((p, i) => p.where === 'body' && p.text !== paras0[i].text).length >= 1;
  check(
    'Replace all replaces every occurrence, in body paragraphs and in table cells, and reports how many',
    allGone && allReplaced && cellsReached && bodiesReached && count2.includes(String(total - 1)),
    JSON.stringify({ total, allGone, allReplaced, cellsReached, bodiesReached, count2, inBody, inCell }),
  );

  // ── ONE Undo takes the whole Replace all back ────────────────────────────────────────────────
  const modelAfterAll = await L.model(ctx);
  await L.press(page, 'Control+z');
  await page.waitForTimeout(180);
  const modelAfterUndo = await L.model(ctx);
  const restored = JSON.stringify(modelAfterUndo) === JSON.stringify(modelAfterOnce);
  check(
    'Undo restores what Replace all changed',
    restored && JSON.stringify(modelAfterAll) !== JSON.stringify(modelAfterOnce),
    JSON.stringify({ oneStep: restored, changedByAll: true, left: countHits(docParas(modelAfterUndo), NEEDLE) }),
  );

  // ── Escape closes the dialog and leaves the document as it was ───────────────────────────────
  await L.press(page, 'Escape');
  await page.waitForTimeout(120);
  const closed = await dialog(page);
  const modelAfterClose = await L.model(ctx);
  check(
    'Escape closes the dialog and leaves the document as it was',
    !closed.open && JSON.stringify(modelAfterClose) === JSON.stringify(modelAfterUndo)
      && JSON.stringify(modelAfterUndo) !== JSON.stringify(original), // the Replace earlier is still in it
    JSON.stringify({ closed: closed.open, untouchedByClose: JSON.stringify(modelAfterClose) === JSON.stringify(modelAfterUndo) }),
  );
});

// Gate probe for COMMENTS: Collaboration ▸ Comments (ops/comments.rs on the engine's
// insert-comment / resolve-comment / delete-comment) and References ▸ Remove (toggleComment).
// The MODEL decides: a comment lands as a catalogue entry plus Start/End marker runs around the
// selected text (zero-width — the page's ink does not move), Resolve flips the thread's flag,
// Delete removes it with its anchors; the panel lists what the engine holds. Statuses are
// exact; an honest refusal is checked where Word would refuse. The RENDER proves the markers:
// the painter hangs the anchors in the left margin (Start dot / End square / the comment's
// number, in the comment's orange), so the margin gains ink on add and loses it on delete —
// measured with getImageData — while the text column's ink never moves.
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
    console.log(`${ok ? 'PASS' : 'FAIL'} comments: ${name}${detail ? ' — ' + detail : ''}`);
    if (!ok) failed++;
  };

  const status = () => page.textContent('#status');
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  const model = async () => JSON.parse(await probe('model'));
  // The comments: (id, text, resolved) and the anchor marker ids in run order.
  const truth = async () => {
    const m = await model();
    const runs = (m.blocks || []).flatMap((b) => b.runs || []);
    return {
      comments: (m.comments || []).map((c) => [c.id, c.text, c.resolved, c.author]),
      anchors: runs.filter((r) => r.comment_anchor).map((r) => r.comment_anchor),
      text: runs.map((r) => r.text).join(''),
    };
  };
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-comments')).display !== 'none');
  const title = () => page.textContent('#comment-title');
  const ids = () =>
    page.evaluate(() =>
      [...document.querySelectorAll('#comment-list .cm-item')].map((e) => `${e.id}:${e.dataset.resolved}`),
    );
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // The buttons live on two tabs: Add / Delete / Resolve / Comments on Collaboration, Remove on
  // References. A re-open repeats the status — wait for the panel, not a status change.
  const TAB_OF = {
    '#add-comment': '[role=tab]#tab-collaboration',
    '#delete-comment': '[role=tab]#tab-collaboration',
    '#resolve-comment': '[role=tab]#tab-collaboration',
    '#comments-panel': '[role=tab]#tab-collaboration',
    '#toggle-comment': '[role=tab]#tab-references',
  };
  const tabOf = async (sel) => {
    const tab = await page.getAttribute(TAB_OF[sel], 'aria-selected');
    if (tab !== 'true') await page.click(TAB_OF[sel]);
  };
  // A ribbon button on ITS tab: the status changes (a toggle, an op, or a refusal).
  const ribbonClick = async (sel) => {
    await tabOf(sel);
    return clickStatus(sel);
  };
  // A bare ribbon button opens the panel: wait for the panel AND for the status to be the
  // button's exact `expected` text (a re-open repeats it, so a change cannot be awaited).
  const openButton = async (sel, expected) => {
    await tabOf(sel);
    await page.click(sel);
    await page.waitForSelector('#ops-comments.open');
    await page.waitForFunction((t) => document.querySelector('#status').textContent === t, expected);
    return status();
  };
  // Type into the panel's input and submit with Enter (the status changes: a blank is a no-op
  // in the panel, so the probe never submits one).
  const submit = async (text) => {
    await page.fill('#comment-value', text);
    const prev = await status();
    await page.press('#comment-value', 'Enter');
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  // Keys reach the editor only from its own focus: click the page first (the click puts the
  // caret somewhere on the line; Home then starts from the line start).
  const focusEditor = () => page.locator('.page').first().click();
  // Select "def" in "abc def": the caret to the line start, four right, three with Shift.
  const selectDef = async () => {
    await focusEditor();
    await page.keyboard.press('Home');
    for (let i = 0; i < 4; i++) await page.keyboard.press('ArrowRight');
    for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
  };
  // The first line's black ink count: A4 at 72 pt margin puts the first line's glyphs inside
  // rows 80–130, columns 96–420 (the links gate's window).
  const ink = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(96, 80, 324, 50).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) if (d[i] < 245 || d[i + 1] < 245 || d[i + 2] < 245) n++;
      return n;
    });
  // The LEFT MARGIN of the first line (columns 40–95, the comment marks' column — the text
  // column starts at 96): non-white pixel count and the orange subset (the marks' colour,
  // r high / b low — the text's black and a link's blue both fail it).
  const margin = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(40, 70, 55, 80).data;
      let any = 0;
      let orange = 0;
      for (let i = 0; i < d.length; i += 4) {
        const [r, g, b] = [d[i], d[i + 1], d[i + 2]];
        if (r < 245 || g < 245 || b < 245) {
          any++;
          if (r > 150 && b < 120 && g < 180) orange++;
        }
      }
      return { any, orange };
    });

  // ── 1. The document
  await page.locator('.page').first().click();
  await page.keyboard.type('abc def');
  check('typing works', (await status()) === 'insert ok', await status());
  const before = await ink();
  const marginBefore = await margin();
  check('the margin is blank before any comment', marginBefore.any === 0, JSON.stringify(marginBefore));

  // ── 2. The Comments button toggles the panel
  let s = await ribbonClick('#comments-panel');
  check('the Comments button opens the panel', s === 'toggleComment ok (comments panel opened)' && (await shown()), s);
  check('the empty panel says so', (await title()) === 'Comments' && (await ids()).length === 0, await title());
  s = await ribbonClick('#comments-panel');
  check('the Comments button closes it again', s === 'toggleComment ok (comments panel closed)' && !(await shown()), s);

  // ── 3. A bare caret is refused: there is nothing to anchor, and the panel stays for the fix
  await focusEditor();
  await page.keyboard.press('Home');
  s = await openButton('#add-comment', 'addComment ok (type the comment, then Enter)');
  check('the Add Comment button opens the panel on its input', s === 'addComment ok (type the comment, then Enter)' && (await shown()), s);
  // The panel focuses its input on the next frame.
  const focused = await page
    .waitForFunction(() => document.activeElement?.id === 'comment-value', null, { timeout: 3000 })
    .then(() => true, () => false);
  check('the input has the keyboard', focused, await page.evaluate(() => document.activeElement?.id));
  s = await submit('note');
  check('a bare caret is refused', s === 'addComment failed — select the text to comment first', s);
  check('the panel stays open after the refusal', await shown());
  check('nothing landed in the model', (await truth()).comments.length === 0);
  await page.keyboard.press('Escape');

  // ── 4. Comment on "def": the model gains the thread and its anchors; the ink does not move
  await selectDef();
  check('the selection is "def"', (await probe('selected')) === 'def', await probe('selected'));
  s = await openButton('#add-comment', 'addComment ok (type the comment, then Enter)');
  s = await submit('  check this  ');
  check('the comment lands with an exact status', s === 'addComment ok (comment "check this" on "def")', s);
  check('the panel stays open and lists the thread', (await shown()) && (await ids()).join() === 'comment-1:false', (await ids()).join());
  check('the title counts the open thread', (await title()) === 'Comments (1)', await title());
  const row = await page.textContent('#comment-1');
  check('the row shows author, anchor and text', row.includes('Current User') && row.includes('“def”') && row.includes('check this'), row);
  let t = await truth();
  check('the model holds the comment', JSON.stringify(t.comments) === JSON.stringify([['1', 'check this', false, 'Current User']]), JSON.stringify(t.comments));
  check(
    'the anchors bracket "def" in run order',
    JSON.stringify(t.anchors) === JSON.stringify([{ Start: '1' }, { End: '1' }]),
    JSON.stringify(t.anchors),
  );
  check('the text is unchanged', t.text === 'abc def', t.text);
  check('the selection is consumed', (await probe('selected')) === '', await probe('selected'));
  check('the page ink did not move', (await ink()) === before, `${before} → ${await ink()}`);
  // The margin proves the markers: Start dot + End square + the reference number, in orange.
  const afterAdd = await margin();
  check(
    'the anchors paint in the margin',
    afterAdd.any > 0 && afterAdd.orange > 0,
    JSON.stringify(afterAdd),
  );

  // ── 5. The ribbon Resolve acts on the comment at the caret (it sits at the range's end)
  s = await ribbonClick('#resolve-comment');
  check('the Resolve button resolves the thread at the caret', s === 'resolveComment ok (resolved comment 1)', s);
  t = await truth();
  check('the model says resolved', t.comments[0] && t.comments[0][2] === true, JSON.stringify(t.comments));
  check('the panel moves it under Resolved', (await ids()).join() === 'comment-1:true' && (await title()) === 'Comments' && (await page.textContent('#comment-list')).includes('Resolved (1)'), await page.textContent('#comment-list'));
  check('its button now says Unresolve', (await page.textContent('#comment-resolve-1')) === 'Unresolve');
  // The panel's own button un-resolves (the React panel's Resolve / Unresolve is one toggle)
  s = await clickStatus('#comment-resolve-1');
  check('the panel re-opens the thread', s === 'resolveComment ok (re-opened comment 1)', s);
  check('the model says open again', (await truth()).comments[0][2] === false);
  check('the panel lists it as open', (await ids()).join() === 'comment-1:false' && (await title()) === 'Comments (1)', await title());
  // Resolve only flips the flag — the anchors (and their margin marks) stay, like Word's.
  const afterResolve = await margin();
  check(
    'the resolved thread keeps its margin marks',
    afterResolve.any > 0 && afterResolve.orange > 0,
    JSON.stringify(afterResolve),
  );

  // ── 6. The panel's Delete removes the thread and its anchors
  s = await clickStatus('#comment-delete-1');
  check('the panel deletes the thread', s === 'deleteComment ok (deleted comment 1)', s);
  t = await truth();
  check('the model has no comment and no anchors left', t.comments.length === 0 && t.anchors.length === 0 && t.text === 'abc def', JSON.stringify(t));
  check('the panel says there are no comments', (await title()) === 'Comments' && (await page.textContent('#comment-list')).includes('No comments yet'), await page.textContent('#comment-list'));
  check('the ink still did not move', (await ink()) === before, `${before} → ${await ink()}`);
  // The anchors went with the thread: the margin is blank again.
  const afterDelete = await margin();
  check('deleting the thread wipes its margin marks', afterDelete.any === 0, JSON.stringify(afterDelete));

  // ── 7. The ribbon Delete acts at the caret; a second comment gets the next id
  await selectDef();
  await openButton('#add-comment', 'addComment ok (type the comment, then Enter)');
  s = await submit('second');
  check('a second comment lands as id 1 again', s === 'addComment ok (comment "second" on "def")', s);
  check('the fresh thread paints its margin marks again', (await margin()).orange > 0, JSON.stringify(await margin()));
  s = await ribbonClick('#delete-comment');
  check('the Delete button deletes the thread at the caret', s === 'deleteComment ok (deleted comment 1)', s);
  check('the margin is blank again after the ribbon delete', (await margin()).any === 0, JSON.stringify(await margin()));
  t = await truth();
  check('the model is clean again', t.comments.length === 0 && t.anchors.length === 0, JSON.stringify(t));
  // With nothing at the caret the ribbon buttons refuse and open the list
  await page.keyboard.press('End');
  s = await ribbonClick('#resolve-comment');
  check('Resolve with nothing at the caret is refused', s === 'resolveComment failed — there is no comment at the caret', s);
  check('and opens the panel', await shown());
  s = await ribbonClick('#delete-comment');
  check('Delete with nothing at the caret is refused', s === 'deleteComment failed — there is no comment at the caret', s);
  await page.keyboard.press('Escape');

  // ── 8. An outside click closes the panel; typing works after the comments
  await ribbonClick('#comments-panel');
  await page.locator('.page').first().click();
  check('a click outside closes the panel', !(await shown()));
  const prev = await status();
  await page.keyboard.type(' ghi');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
  check('typing works after the comments', (await status()) === 'insert ok', await status());
  t = await truth();
  check('the text kept everything but the comments', t.text === 'abc def ghi' && t.anchors.length === 0, t.text);

  // ── 9. References ▸ Remove toggles the same panel — on a FRESH page: the tab panel keys its
  // groups by id and both tabs have a `comments` group, so a tab switch keeps the first one's
  // buttons on screen (a ribbon bug outside this family — noted, not worked around in the app).
  await page.close();
  const ref = await ctx.newPage();
  ref.on('pageerror', (e) => errors.push(e.message));
  ref.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await ref.goto(url, { waitUntil: 'networkidle' });
  await ref.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');
  await ref.evaluate(() => window.woSetEditMode(true));
  const refStatus = () => ref.textContent('#status');
  const refShown = () =>
    ref.evaluate(() => getComputedStyle(document.querySelector('#ops-comments')).display !== 'none');
  await ref.click('[role=tab]#tab-references');
  let prevRef = await refStatus();
  await ref.click('#toggle-comment');
  await ref.waitForFunction((p) => document.querySelector('#status').textContent !== p, prevRef);
  s = await refStatus();
  check('Remove (References) opens the comments panel', s === 'toggleComment ok (comments panel opened)' && (await refShown()), s);
  await ref.keyboard.press('Escape');
  check('Escape closes the panel', !(await refShown()));
  await ref.click('#toggle-comment');
  await ref.waitForSelector('#ops-comments.open');
  await ref.locator('.page').first().click();
  check('a click outside closes the panel', !(await refShown()));
  const refModel = JSON.parse(await ref.evaluate(() => window.woProbe('model')));
  check('the fresh document has no comments', (refModel.comments || []).length === 0, JSON.stringify(refModel.comments));

  // ── 10. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  console.log(`MODULE ${failed === 0 ? 'OK' : `FAILED ${failed} CHECKS`}`);
  await browser.close();
  process.exit(failed > 0 ? 1 : 0);
})().catch((e) => {
  console.log(`FAIL comments: probe crashed — ${e.message.split('\n')[0]}`);
  console.log((e.stack || '').split('\n').slice(1, 3).join('\n'));
  process.exit(2);
});

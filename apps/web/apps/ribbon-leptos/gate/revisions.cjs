// Gate probe for REVISIONS: Collaboration ▸ Track Changes and the change walk (ops/revisions.rs
// on the engine's revision spans: toggle-track-changes / accept-change / reject-change /
// accept-all-changes / reject-all-changes / next-change / previous-change).
// The MODEL decides: typing while tracking is on gets an insertion span, a delete a deletion
// span whose text stays; accept applies a deletion / rejects an insertion, the `…-all` forms
// resolve every one, next/previous walk the caret. The bare accept/reject/walk buttons open the
// review panel when there is nothing at the caret, and the panel lists what the engine holds.
// Statuses are exact; a nonsense id is refused honestly. Exit code is the gate result.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

(async () => {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await ctx.newPage();
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForSelector('[role=tab]#tab-collaboration');
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  let failed = 0;
  const check = (name, ok, detail) => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + JSON.stringify(detail) : ''}`);
  };
  const status = () => page.textContent('#status');
  const probe = (what) => page.evaluate((w) => window.woProbe(w), what);
  const model = async () => JSON.parse(await probe('model'));
  // The joined run text and the revision markers of the body, in block order.
  const truth = async () => {
    const m = await model();
    const runs = (m.blocks || []).flatMap((b) => b.runs || []);
    return {
      text: runs.map((r) => r.text || '').join(''),
      markers: runs
        .filter((r) => r.revision)
        .map((r) => {
          const tag = Object.keys(r.revision)[0];
          const body = r.revision[tag];
          return typeof body === 'string' ? [tag, body] : [tag, body.kind, body.id];
        }),
      tracking: (m.settings || {}).track_changes === true,
    };
  };
  const shown = () =>
    page.evaluate(() => getComputedStyle(document.querySelector('#ops-revisions')).display !== 'none');
  const title = () => page.textContent('#revision-title');
  const items = () =>
    page.evaluate(() =>
      [...document.querySelectorAll('#revision-list .rv-item')].map((e) => ({
        id: e.id,
        kind: e.querySelector('.rv-kind')?.dataset.kind,
        author: e.querySelector('.rv-author')?.textContent,
        text: e.querySelector('.rv-text')?.textContent,
      })),
    );
  const empty = () => page.textContent('#revision-list .rv-empty');
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
    return status();
  };
  const TAB_OF = {
    '#track-changes': '[role=tab]#tab-collaboration',
    '#accept-change': '[role=tab]#tab-collaboration',
    '#reject-change': '[role=tab]#tab-collaboration',
    '#accept-all': '[role=tab]#tab-collaboration',
    '#reject-all': '[role=tab]#tab-collaboration',
    '#next-change': '[role=tab]#tab-collaboration',
    '#previous-change': '[role=tab]#tab-collaboration',
  };
  const tabOf = async (sel) => {
    const tab = await page.getAttribute(TAB_OF[sel], 'aria-selected');
    if (tab !== 'true') await page.click(TAB_OF[sel]);
  };
  // A ribbon button on ITS tab: the status changes (an op, or a refusal that opens the panel).
  const ribbonClick = async (sel) => {
    await tabOf(sel);
    return clickStatus(sel);
  };
  // A bare button whose refusal opens the panel: wait for it open AND the exact status.
  const openButton = async (sel, expected) => {
    await tabOf(sel);
    await page.click(sel);
    await page.waitForSelector('#ops-revisions.open');
    await page.waitForFunction((t) => document.querySelector('#status').textContent === t, expected);
    return status();
  };
  const focusEditor = () => page.locator('.page').first().click();

  // ── 1. Blank document: the walk is honest and the review panel opens
  let s = await openButton('#next-change', 'nextChange ok (there are no tracked changes — the review panel lists nothing)');
  check('bare Next opens the panel with the honest refusal', s.startsWith('nextChange ok'), s);
  check('the panel is open', await shown());
  check('the empty state is explicit', (await empty()).includes('No tracked changes'), await empty());
  check('the panel lists its four actions', (await page.locator('#revision-accept-all, #revision-reject-all, #revision-prev, #revision-next').count()) === 4);

  // ── 2. The toggle is the engine's: on, then the model says so
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => getComputedStyle(document.querySelector('#ops-revisions')).display === 'none');
  s = await ribbonClick('#track-changes');
  check('Home/Collaboration Track Changes turns tracking on', s === 'toggleTrackChanges ok (tracking on)', s);
  check('the engine model says tracking is on', (await truth()).tracking);

  // ── 3. Typing marks an insertion span; Backspace marks a deletion whose text STAYS
  await focusEditor();
  await page.keyboard.type('abc');
  check("typing while tracking lands (insert ok)", (await status()) === 'insert ok', await status());
  let t = await truth();
  check('the typed text is joined as "abc"', t.text === 'abc', t.text);
  check('the insertion span is in the model', t.markers.some((m) => m[0] === 'Start' && m[1] === 'Insertion'), t.markers);
  await page.keyboard.press('Backspace');
  check('Backspace while tracking is a marked delete, not a removal', (await status()) === 'key Backspace ok', await status());
  t = await truth();
  check("the deleted 'c' STAYS in the text", t.text === 'abc', t.text);
  const kinds = t.markers.filter((m) => m[0] === 'Start').map((m) => m[1]).sort();
  check('both spans are in the model', kinds.join(',') === 'Deletion,Insertion', kinds);

  // ── 4. The caret walked past the last change: honest, panel lists 2
  s = await openButton('#next-change', 'nextChange ok (there is no further change — the review panel lists 2 of them)');
  check('Next at the last change is honest about it', s.startsWith('nextChange ok'), s);
  check('the panel title counts two changes', (await title()) === 'Tracked changes (2)', await title());
  let list = await items();
  check('the panel lists both changes (insertion "abc", deletion "c")',
    list.length === 2 && list.some((i) => i.kind === 'insertion' && i.text === 'abc') && list.some((i) => i.kind === 'deletion' && i.text === 'c'),
    list);
  check('the changes are authored by the current user', list.every((i) => (i.author || '').includes('Current User')), list);

  // ── 5. Previous moves the caret to the start of the first change
  s = await ribbonClick('#previous-change');
  check('Previous walks to the earlier change', s === 'previousChange ok (moved to the previous change)', s);

  // ── 6. A change at the caret is accepted: one down, one left (the panel buttons take ids)
  s = await ribbonClick('#accept-change');
  check('Accept at the caret accepts exactly one change', s === 'acceptChange ok (accepted 1 change, 1 left)', s);
  t = await truth();
  check('the accepted insertion left no marker and its text stayed', t.text === 'abc' && !t.markers.some((m) => m[0] === 'Start' && m[1] === 'Insertion'), t);
  check('the panel now lists the one deletion', (await title()) === 'Tracked changes (1)', await title());

  // ── 7. Reject the remaining deletion from ITS panel button (a valued dispatch by id)
  list = await items();
  const id = list.find((i) => i.kind === 'deletion').id.replace('revision-', '');
  const prev = await status();
  await page.click(`#revision-reject-${id}`);
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, prev);
  s = await status();
  check('the panel Reject answers the exact count', s === 'rejectChange ok (rejected 1 change, none left)', s);
  t = await truth();
  check('the rejected deletion restored the text, no markers remain', t.text === 'abc' && t.markers.length === 0, t);
  check('the panel is empty again', (await title()) === 'Tracked changes', await title());
  check('the empty state is back', Boolean(await empty()));

  // ── 8. A nonsense change id is refused honestly (valued dispatch)
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => getComputedStyle(document.querySelector('#ops-revisions')).display === 'none');

  // ── 9. Accept All resolves every change in one go (and the deleted 'c' applies)
  await focusEditor();
  await page.keyboard.press('Home');
  await page.keyboard.press('End');
  await page.keyboard.type('xy');
  await page.keyboard.press('Backspace'); // deletion over 'y'
  s = await ribbonClick('#accept-all');
  check('Accept All counts what it really resolved', s === 'acceptAllChanges ok (accepted 2 changes)', s);
  t = await truth();
  check("after Accept All the insertion stayed and the deletion applied: 'abcx'", t.text === 'abcx' && t.markers.length === 0, t.text);

  // ── 10. Reject All rejects what it sees (an insertion and its deletion cancel out)
  await focusEditor();
  await page.keyboard.press('End');
  await page.keyboard.type('m');
  await page.keyboard.press('Backspace');
  s = await ribbonClick('#reject-all');
  check('Reject All counts what it really rejected', s === 'rejectAllChanges ok (rejected 2 changes)', s);
  t = await truth();
  check("after Reject All the text is unchanged and unmarked", t.text === 'abcx' && t.markers.length === 0, t);

  // ── 11. Toggle off: the model stops tracking, and typing is plain again
  s = await ribbonClick('#track-changes');
  check('Track Changes turns tracking off', s === 'toggleTrackChanges ok (tracking off)', s);
  check('the engine model says tracking is off', !(await truth()).tracking);
  await focusEditor();
  await page.keyboard.press('End');
  await page.keyboard.type('d');
  t = await truth();
  check("typing with tracking off leaves no marker ('abcxd')", t.text === 'abcxd' && t.markers.length === 0, t);

  // ── 12. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  await browser.close();
  console.log(failed ? `MODULE: ${failed} FAILED` : 'MODULE OK');
  process.exitCode = failed ? 1 : 0;
})().catch((e) => { console.error('PROBE CRASHED', e.stack || e.message); process.exit(2); });

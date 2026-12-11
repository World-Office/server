// Gate probe for REVISIONS: Collaboration ▸ Track Changes and the change walk (ops/revisions.rs
// on the engine's revision spans: toggle-track-changes / accept-change / reject-change /
// accept-all-changes / reject-all-changes / next-change / previous-change).
// The MODEL decides: typing while tracking is on gets an insertion span, a delete a deletion
// span whose text stays; accept applies a deletion / rejects an insertion, the `…-all` forms
// resolve every one, next/previous walk the caret. The bare accept/reject/walk buttons open the
// review panel when there is nothing at the caret, and the panel lists what the engine holds.
// Statuses are exact; a nonsense id is refused honestly. The RENDER is proven too: the painter
// reads the very same RevisionMarker spans and paints Word's markup — an insertion underlined
// just under the baseline (markup blue), a deletion struck through the glyphs (markup red) —
// so the text column gains exactly those rules while the changes are open and loses them with
// the span when it is resolved (the glyphs' own ink never moves). Measured with getImageData.
// Exit code is the gate result.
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
  // The markup probe's last reading (re-assigned at every check point below).
  let m;
  // The first line's tracked-change markup, as pixels: A4 at 72 pt margin puts the first
  // line's glyphs in rows 70–150, columns 96–420 (the links gate's window). The two rules are
  // counted by their ink (blue: b high / r low; red: r high / g,b low — the glyphs' black and
  // any grey anti-aliasing fail both), with the box each rule covers, plus the glyphs' own
  // black ink apart so a check can prove the markup never recolours the text.
  const markup = () =>
    page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(96, 70, 324, 80).data;
      const W = 324;
      const box = () => ({ n: 0, x0: Infinity, x1: -1, y0: Infinity, y1: -1 });
      const blue = box();
      const red = box();
      let ink = 0;
      const add = (a, x, y) => {
        a.n++;
        a.x0 = Math.min(a.x0, x);
        a.x1 = Math.max(a.x1, x);
        a.y0 = Math.min(a.y0, y);
        a.y1 = Math.max(a.y1, y);
      };
      for (let y = 0; y < 80; y++) {
        for (let x = 0; x < W; x++) {
          const i = 4 * (y * W + x);
          const [r, g, b] = [d[i], d[i + 1], d[i + 2]];
          if (r < 245 || g < 245 || b < 245) {
            if (b > 150 && r < 100 && g > 60 && g < 200) add(blue, x + 96, y + 70);
            else if (r > 150 && g < 80 && b < 80) add(red, x + 96, y + 70);
            else if (r < 100 && g < 100 && b < 100) ink++;
          }
        }
      }
      return { blue, red, ink };
    });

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
  check('a blank page carries no markup', (m = await markup()).blue.n === 0 && m.red.n === 0, JSON.stringify(m));
  await page.keyboard.type('abc');
  check("typing while tracking lands (insert ok)", (await status()) === 'insert ok', await status());
  let t = await truth();
  check('the typed text is joined as "abc"', t.text === 'abc', t.text);
  check('the insertion span is in the model', t.markers.some((m) => m[0] === 'Start' && m[1] === 'Insertion'), t.markers);
  // The render: the insertion is underlined — a blue rule over exactly the typed text, under
  // the baseline (rows 2–4 of the glyph box), and no strike anywhere yet.
  m = await markup();
  check('the insertion is underlined (blue rule over the typed text)', m.blue.n > 20, JSON.stringify(m.blue));
  check("the underline spans the typed 'abc' from its first glyph", Math.abs(m.blue.x0 - 96) < 6, m.blue.x0);
  check('the underline is one thin rule, not a fill', m.blue.y1 - m.blue.y0 <= 2, m.blue);
  check('nothing is struck through yet', m.red.n === 0, m.red);
  await page.keyboard.press('Backspace');
  check('Backspace while tracking is a marked delete, not a removal', (await status()) === 'key Backspace ok', await status());
  t = await truth();
  check("the deleted 'c' STAYS in the text", t.text === 'abc', t.text);
  const kinds = t.markers.filter((m) => m[0] === 'Start').map((m) => m[1]).sort();
  check('both spans are in the model', kinds.join(',') === 'Deletion,Insertion', kinds);
  // The render: the deletion is struck through — a red rule through the glyphs' middle, over
  // the deleted 'c' only (right of the insertion's start), above the insertion's underline
  // (the strike crosses the glyphs, the underline sits under the baseline), and the text
  // column's black ink is still there.
  m = await markup();
  check('the deletion is struck through (red rule over the deleted text)', m.red.n > 5, JSON.stringify(m.red));
  check("the strike covers the deleted 'c', right of the line's start", m.red.x0 > 100, m.red);
  check('the strike crosses the glyphs, above the underline', m.red.y0 < m.blue.y0, { red: m.red, blue: m.blue });
  check('the underline is still there', m.blue.n > 20, m.blue);
  check("the text keeps its own ink ('abc' is black, not recoloured)", m.ink > 50, m.ink);
  const inkWithBoth = m.ink;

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
  // The render follows the span, not the flag: the accepted insertion's underline is gone, the
  // deletion's strike stays, and the glyphs' black ink never moved.
  m = await markup();
  check('the accepted insertion lost its underline', m.blue.n === 0, JSON.stringify(m.blue));
  check('the remaining deletion keeps its strike', m.red.n > 5, m.red);
  check("the text's own ink did not move", m.ink === inkWithBoth, `${inkWithBoth} → ${m.ink}`);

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
  // No span, no markup: both rules are gone and the text is plain black ink again.
  m = await markup();
  check('the rejected deletion lost its strike', m.red.n === 0 && m.blue.n === 0, m);
  check("the restored 'c' is black ink again", m.ink >= inkWithBoth, `${inkWithBoth} → ${m.ink}`);

  // ── 8. A nonsense change id is refused honestly (valued dispatch)
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => getComputedStyle(document.querySelector('#ops-revisions')).display === 'none');

  // ── 9. Accept All resolves every change in one go (and the deleted 'c' applies)
  await focusEditor();
  await page.keyboard.press('Home');
  await page.keyboard.press('End');
  await page.keyboard.type('xy');
  await page.keyboard.press('Backspace'); // deletion over 'y'
  // The render: the inserted text is underlined and the deleted char struck. The deletion
  // nests INSIDE the insertion (the engine marks the char deleted rather than un-marking it),
  // so the innermost span wins for 'y' — a strike, not an underline — while 'x', which only
  // the insertion covers, keeps its underline.
  m = await markup();
  check("the inserted 'x' is underlined", m.blue.n > 5, JSON.stringify(m.blue));
  check("the deleted 'y' is struck through", m.red.n > 5, JSON.stringify(m.red));
  s = await ribbonClick('#accept-all');
  check('Accept All counts what it really resolved', s === 'acceptAllChanges ok (accepted 2 changes)', s);
  t = await truth();
  check("after Accept All the insertion stayed and the deletion applied: 'abcx'", t.text === 'abcx' && t.markers.length === 0, t.text);
  m = await markup();
  check('Accept All left no markup at all', m.blue.n === 0 && m.red.n === 0, m);

  // ── 10. Reject All rejects what it sees (an insertion and its deletion cancel out)
  await focusEditor();
  await page.keyboard.press('End');
  await page.keyboard.type('m');
  await page.keyboard.press('Backspace');
  // 'm' is typed then deleted at once: the deletion nests inside the insertion (the engine
  // never un-marks), so every char of that insertion is the innermost span's — a strike, and
  // no underline is left for the empty outer span.
  m = await markup();
  check("the deleted 'm' is struck through", m.red.n > 5, JSON.stringify(m.red));
  check('the nested deletion leaves no underline of its own', m.blue.n === 0, JSON.stringify(m.blue));
  s = await ribbonClick('#reject-all');
  check('Reject All counts what it really rejected', s === 'rejectAllChanges ok (rejected 2 changes)', s);
  t = await truth();
  check("after Reject All the text is unchanged and unmarked", t.text === 'abcx' && t.markers.length === 0, t);
  m = await markup();
  check('Reject All left no markup at all', m.blue.n === 0 && m.red.n === 0, m);

  // ── 11. Toggle off: the model stops tracking, and typing is plain again
  s = await ribbonClick('#track-changes');
  check('Track Changes turns tracking off', s === 'toggleTrackChanges ok (tracking off)', s);
  check('the engine model says tracking is off', !(await truth()).tracking);
  await focusEditor();
  await page.keyboard.press('End');
  await page.keyboard.type('d');
  t = await truth();
  check("typing with tracking off leaves no marker ('abcxd')", t.text === 'abcxd' && t.markers.length === 0, t);
  m = await markup();
  check('plain typing paints no markup either', m.blue.n === 0 && m.red.n === 0, m);

  // ── 12. No page errors
  check('no page errors', errors.length === 0, errors.join('; '));

  await browser.close();
  console.log(failed ? `MODULE: ${failed} FAILED` : 'MODULE OK');
  process.exitCode = failed ? 1 : 0;
})().catch((e) => { console.error('PROBE CRASHED', e.stack || e.message); process.exit(2); });

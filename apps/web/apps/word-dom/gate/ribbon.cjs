// Flow "ribbon" — in a narrow window (the side-by-side demo frame is ~640 px wide) the ribbon's
// groups are wider than the strip: a person must be able to scroll them left and right with the
// controls at the ribbon's ends instead of losing the right-hand groups, and the tab strip must
// still show all six tabs. Opens the editor in a REAL 640 × 900 context (lib.cjs's open() is
// 1280 wide) and measures the laid-out DOM — the browser's own scrollWidth / clientWidth /
// scrollLeft and boxes, never a status string.
const { chromium } = require('@playwright/test');

const WIDTH = 640;
const HEIGHT = 900;
const TABS = ['File', 'Home', 'Insert', 'Layout', 'Review', 'View'];

let failed = 0;
const check = (name, ok, detail) => {
  console.log(`${ok ? 'PASS' : 'FAIL'} ribbon: ${name}${detail ? ' — ' + detail : ''}`);
  if (!ok) failed++;
};

// The ribbon as the browser lays it out: the viewport's content and visible widths, where it is
// scrolled to, and the scroll controls — the row's buttons OUTSIDE the clipped content, one at
// each end of the viewport — with what a person or a screen reader sees of them.
const ribbon = (page) =>
  page.evaluate(() => {
    const vp = document.querySelector('.ribbon');
    const row = vp.parentElement;
    const vr = vp.getBoundingClientRect();
    const controls = [...row.querySelectorAll('button')]
      .filter((b) => !vp.contains(b))
      .map((b) => {
        const r = b.getBoundingClientRect();
        return {
          name: (b.getAttribute('aria-label') || '').trim(),
          title: b.title,
          icon: !!b.querySelector('svg'),
          shown: r.width > 0 && r.height > 0,
          x: r.left + r.width / 2,
          y: r.top + r.height / 2,
          // Which end of the viewport the control sits at: to its left, or to its right.
          end: r.right <= vr.left + 1 ? 'left' : r.left >= vr.right - 1 ? 'right' : 'over',
        };
      });
    return {
      win: window.innerWidth,
      scrollWidth: vp.scrollWidth,
      clientWidth: vp.clientWidth,
      scrollLeft: vp.scrollLeft,
      controls,
    };
  });

// The control at `end` of the ribbon, as a real pointer would click it — at the centre of its box.
// Its box must be there, with a name and a tooltip, outside the clipped content.
async function clickControl(page, end) {
  const m = await ribbon(page);
  const c = m.controls.find((x) => x.end === end);
  if (!c) throw new Error(`no scroll control at the ${end} end of the ribbon`);
  await page.mouse.click(c.x, c.y);
  return c;
}

// Click the control at `end` until the ribbon stops moving (one page a click), at most `max`
// clicks; returns the measures before and after, and how many clicks moved the ribbon.
async function turnUntilStill(page, end, max = 6) {
  const before = await ribbon(page);
  let prev = before;
  let clicks = 0;
  while (clicks < max) {
    await clickControl(page, end);
    const now = await ribbon(page);
    if (now.scrollLeft === prev.scrollLeft) break;
    clicks++;
    prev = now;
  }
  return { before, after: await ribbon(page), clicks };
}

const atEnd = (m) => m.scrollLeft + m.clientWidth >= m.scrollWidth - 1;
const summary = (m) =>
  JSON.stringify({
    win: m.win,
    scrollWidth: m.scrollWidth,
    clientWidth: m.clientWidth,
    scrollLeft: m.scrollLeft,
    controls: m.controls.map((c) => [c.name, c.end, c.shown]),
  });

(async () => {
  let browser;
  const errors = [];
  try {
    browser = await chromium.launch();
    const ctx = await browser.newContext({ viewport: { width: WIDTH, height: HEIGHT } });
    const page = await ctx.newPage();
    page.on('pageerror', (e) => errors.push(e.message));
    page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
    await page.goto(process.argv[2] + '?doc=letter.docx', { waitUntil: 'load' });
    await page.waitForSelector('.page', { timeout: 20000 });
    await page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
    // The controls follow the first layout (the editor measures the ribbon once it is mounted).
    await page.waitForFunction(
      () => {
        const vp = document.querySelector('.ribbon');
        const row = vp && vp.parentElement;
        return !!row && [...row.querySelectorAll('button')].some((b) => !vp.contains(b) && b.getClientRects().length > 0);
      },
      { timeout: 5000 },
    );

    // ── the groups are wider than the ribbon, and the row answers with a control at each end ───
    const m = await ribbon(page);
    check(
      'at 640 px the ribbon content is wider than the ribbon',
      m.win === WIDTH && m.scrollWidth > m.clientWidth,
      `window ${m.win}; content ${m.scrollWidth} px in a ${m.clientWidth} px ribbon`,
    );

    // ── the right control: a page a click, until the ribbon is at its end ──────────────────────
    const right = await turnUntilStill(page, 'right');
    const rc = right.after.controls.find((c) => c.end === 'right');
    check(
      'a right scroll control moves the ribbon to its end',
      right.clicks >= 1 &&
        right.before.scrollLeft === 0 &&
        right.after.scrollLeft > 0 &&
        atEnd(right.after) &&
        right.after.scrollWidth === m.scrollWidth &&
        !!rc &&
        rc.shown &&
        rc.icon &&
        rc.name.length > 0 &&
        rc.title === rc.name &&
        /right/i.test(rc.name),
      `${right.clicks} click(s) — ${summary(right.after)}`,
    );

    // ── the left control: back, a page a click, until the ribbon is at its start ────────────────
    const left = await turnUntilStill(page, 'left');
    const lc = left.after.controls.find((c) => c.end === 'left');
    check(
      'a left scroll control moves it back to the start',
      left.clicks >= 1 &&
        left.after.scrollLeft === 0 &&
        left.after.clientWidth === m.clientWidth &&
        !!lc &&
        lc.shown &&
        lc.icon &&
        lc.name.length > 0 &&
        lc.title === lc.name &&
        /left/i.test(lc.name),
      `${left.clicks} click(s) — ${summary(left.after)}`,
    );

    // ── the tab strip: all six tabs, each within the window ─────────────────────────────────────
    const tabs = await page.$$eval('.tabs [role="tab"]', (ts) =>
      ts.map((t) => {
        const r = t.getBoundingClientRect();
        return { name: t.textContent.trim(), left: r.left, right: r.right, width: r.width, height: r.height };
      }),
    );
    const win = await page.evaluate(() => window.innerWidth);
    const inside = (t) => t.width > 0 && t.height > 0 && t.left >= 0 && t.right <= win;
    check(
      'the tab strip still shows all six tabs at 640 px',
      tabs.length === 6 && tabs.map((t) => t.name).join(',') === TABS.join(',') && tabs.every(inside),
      JSON.stringify(tabs.map((t) => [t.name, Math.round(t.left), Math.round(t.right)])),
    );

    check('no page errors', errors.length === 0, errors.join(' | '));
  } catch (e) {
    check('flow ran to the end', false, e.message.split('\n')[0]);
    check('no page errors', errors.length === 0, errors.join(' | '));
  } finally {
    if (browser) await browser.close().catch(() => {});
  }
  console.log(failed ? `FLOW ribbon: ${failed} FAILED` : 'FLOW ribbon: OK');
  process.exitCode = failed ? 1 : 0;
})();

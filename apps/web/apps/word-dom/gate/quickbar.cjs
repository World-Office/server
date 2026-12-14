// Flow "quickbar" — the document-level quick commands at the right end of the tab strip (Undo, Redo,
// Save) sit INSIDE the strip like Word's quick-access buttons: a button box that hangs below the
// strip's bottom border paints over the ribbon body and takes the clicks meant for its first row.
// Measures the boxes the browser lays out — getBoundingClientRect of the strip, the quick group, the
// ribbon and every quick button, in a real browser — never a status string.
const L = require('./lib.cjs');

let failed = 0;
const check = (name, ok, detail) => {
  console.log(`${ok ? 'PASS' : 'FAIL'} quickbar: ${name}${detail ? ' — ' + detail : ''}`);
  if (!ok) failed++;
};

// Where the strip, the quick group, the ribbon and each quick button sit: the border-box in CSS
// pixels from the top of the window, as getBoundingClientRect reports it.
const boxes = (page) =>
  page.evaluate(() => {
    const r = (el) => {
      if (!el) return null;
      const b = el.getBoundingClientRect();
      return { top: +b.top.toFixed(1), bottom: +b.bottom.toFixed(1), left: +b.left.toFixed(1), right: +b.right.toFixed(1) };
    };
    const quick = document.querySelector('.quick');
    return {
      strip: r(document.querySelector('.tabstrip')),
      quick: r(quick),
      ribbon: r(document.querySelector('.ribbon')),
      buttons: quick
        ? [...quick.querySelectorAll('button')].map((b) => ({ name: (b.getAttribute('aria-label') || b.textContent).trim(), ...r(b) }))
        : [],
    };
  });

(async () => {
  let ctx;
  try {
    ctx = await L.open(process.argv[2], '?doc=letter.docx');
    await ctx.page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
    const m = await boxes(ctx.page);

    // Undo, Redo and Save are the three quick commands; a missing button must not pass vacuously.
    const three = m.buttons.map((b) => b.name).join(',') === 'Undo,Redo,Save' && m.strip && m.ribbon;
    const summary = JSON.stringify({
      strip: m.strip && [m.strip.top, m.strip.bottom],
      quick: m.quick && [m.quick.top, m.quick.bottom],
      ribbonTop: m.ribbon && m.ribbon.top,
      buttons: m.buttons.map((b) => [b.name, b.top, b.bottom]),
    });

    // ── the strip's bottom edge is its border-box bottom: every button ends ≥ 3 px above it ──────
    const clearance = three ? Math.min(...m.buttons.map((b) => m.strip.bottom - b.bottom)) : null;
    check(
      "the quick buttons end at least 3 px above the strip's bottom edge",
      three && m.buttons.every((b) => b.bottom > b.top) && clearance >= 3,
      `${summary} — smallest clearance ${clearance === null ? 'n/a' : clearance.toFixed(1)} px`,
    );

    // ── the ribbon body starts at the strip's bottom: no button box reaches into it ──────────────
    check(
      'no quick button overlaps the ribbon body',
      three && m.buttons.every((b) => b.bottom <= m.ribbon.top),
      summary,
    );

    check('no page errors', ctx.errors.length === 0, ctx.errors.join(' | '));
  } catch (e) {
    check('flow ran to the end', false, e.message.split('\n')[0]);
  } finally {
    if (ctx) await ctx.browser.close().catch(() => {});
  }
  console.log(failed ? `FLOW quickbar: ${failed} FAILED` : 'FLOW quickbar: OK');
  process.exitCode = failed ? 1 : 0;
})();

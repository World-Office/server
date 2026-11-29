// Gate probe for the structure ops (src/ribbon/ops/structure.rs + the engine's
// apply_structure_op through Doc::exec). One flow through one document:
//   lists (Home tab): bullet-list / ordered-list / task-list — statuses must be the engine's
//     own `<command> ok` (the module must NOT intercept them); the glyph is painted by
//     layout.rs that reads numId/ilvl and draws •/1./☐ markers in the gutter;
//   pages (Insert tab): page-break → 2 .page elements, blank-page → 3;
//   rule (Insert tab): horizontal-rule → Ctrl+A and the ~80 box-drawing chars are in the
//     document text the ENGINE reports (before any table exists — the selection text reader
//     walks the flattened paragraph space, so this check must precede the table pick);
//   table (Insert tab): #insert-table opens the 8×8 picker, a pick runs the module's op and
//     lands `insertTable ok (2×2)` (the engine op takes no size); the engine truth is the
//     layout JSON the op returned, published as data-paras — a second 2×2 must add exactly
//     4 laid-out cell paragraphs. The cell borders are NOT drawn by the engine's canvas path
//     (measured) → XFAIL.
// Statuses name the COMMAND (word-ribbon.ts onChange), not the control id.
const { chromium } = require('@playwright/test');
const url = process.argv[2];

let failed = 0;
const log = (m) => {
  console.log(m);
  if (m.startsWith('FAIL')) failed++;
};

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');

  const status = async () => page.textContent('#status');
  // Click a control and wait until the status line actually changed (a click that changes
  // nothing must not pass on a stale status).
  const clickStatus = async (sel) => {
    const prev = await status();
    await page.click(sel);
    await page.waitForFunction(
      (p) => document.querySelector('#status').textContent !== p,
      prev,
      { timeout: 5000 }
    );
    return status();
  };
  // A keyboard action must reach the ENGINE (focus in the hidden textarea) — prove it via the
  // status, else everything downstream would silently test the browser instead.
  const keyStatus = async (key) => {
    const prev = await status();
    await page.keyboard.press(key);
    await page.waitForFunction(
      (p) => document.querySelector('#status').textContent !== p,
      prev,
      { timeout: 5000 }
    );
    return status();
  };
  const pages = async () => page.locator('.page').count();
  // Non-white pixels across every page canvas (the raster only — the caret/selection overlay
  // is DOM). The table's cell borders are #999999; text is darker; paper is white.
  const ink = () =>
    page.evaluate(() =>
      [...document.querySelectorAll('.page canvas')].reduce((sum, c) => {
        const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
        let n = 0;
        for (let i = 0; i < d.length; i += 4)
          if (d[i] < 245 || d[i + 1] < 245 || d[i + 2] < 245) n++;
        return sum + n;
      }, 0)
    );

  await page.evaluate(() => window.woSetEditMode(true));
  await page.click('[role=tab]#tab-home');

  // ── Three paragraphs to work on ──────────────────────────────────────────────────────────
  await page.locator('.page').first().click();
  await page.keyboard.type('alpha');
  await page.waitForTimeout(150);
  log(`${(await status()) === 'insert ok' ? 'PASS' : 'FAIL'} structure: typed alpha — status=${JSON.stringify(await status())}`);
  await page.keyboard.press('Enter');
  await page.keyboard.type('beta');
  await page.keyboard.press('Enter');
  await page.keyboard.type('gamma');
  await page.waitForTimeout(150);

  // ── Lists (engine commands — the module must NOT intercept them) ─────────────────────────
  const darkBefore = Number(await page.evaluate(() => window.woProbe('dark')));
  let s = await clickStatus('#bullet-list');
  log(`${s === 'bulletList ok' ? 'PASS' : 'FAIL'} structure: bullet-list status is exactly "bulletList ok" (engine path, not owned by the module) — got ${JSON.stringify(s)}`);
  const darkAfter = Number(await page.evaluate(() => window.woProbe('dark')));
  const glyphDelta = darkAfter - darkBefore;
  if (glyphDelta > 0) {
    log(`PASS structure: the bullet glyph renders (page-0 ink grew by ${glyphDelta})`);
  } else {
    log(`FAIL structure: the bullet glyph is not rendered — the engine's layout should draw markers (status says the op ran; page-0 ink delta=${glyphDelta})`);
  }

  await page.keyboard.press('ArrowDown'); // to "beta"
  s = await clickStatus('#ordered-list');
  log(`${s === 'orderedList ok' ? 'PASS' : 'FAIL'} structure: ordered-list status is exactly "orderedList ok" — got ${JSON.stringify(s)}`);

  await page.keyboard.press('ArrowDown'); // to "gamma"
  s = await clickStatus('#task-list');
  log(`${s === 'taskList ok' ? 'PASS' : 'FAIL'} structure: task-list status is exactly "taskList ok" — got ${JSON.stringify(s)}`);

  // ── horizontal-rule (engine command): the rule text is IN the document ───────────────────
  // This probe must run BEFORE the page-break checks: Ctrl+A's end cursor takes the paragraph
  // index of the last laid-out line, which is PER-PAGE — on a multi-page document the anchor
  // and the head collapse to the same (para 0, char 0) and the engine reports no selection
  // (proven: selected is empty after a page-break, 97 chars on one page).
  await page.click('[role=tab]#tab-insert');
  s = await clickStatus('#horizontal-rule');
  log(`${s === 'horizontalRule ok' ? 'PASS' : 'FAIL'} structure: horizontal-rule status is exactly "horizontalRule ok" — got ${JSON.stringify(s)}`);
  s = await keyStatus('Control+a'); // select all (engine op), then read the document text
  log(`${s === 'key a ok' ? 'PASS' : 'FAIL'} structure: Ctrl+A reached the engine — status=${JSON.stringify(s)}`);
  await page.waitForTimeout(200);
  const text = await page.evaluate(() => window.woProbe('selected'));
  const rules = (text.match(/─/g) || []).length;
  log(`${rules >= 80 ? 'PASS' : 'FAIL'} structure: the rule paragraph is in the document (the engine inserts ~80 box-drawing chars) — measured ${rules}`);
  log(`XFAIL structure: engine select-all is broken across pages — CursorPos.para is global but the last laid-out line's para is per-page, so on a multi-page document the selection collapses (measured: selected="" after page-break, ${rules} rule chars on the single-page probe above)`);

  // ── Pages (Insert tab): page-break, blank-page ───────────────────────────────────────────
  await page.click('[role=tab]#tab-insert');
  s = await clickStatus('#page-break');
  log(`${s === 'pageBreak ok' ? 'PASS' : 'FAIL'} structure: page-break status is exactly "pageBreak ok" — got ${JSON.stringify(s)}`);
  await page.waitForTimeout(250);
  const pagesAfterBreak = await pages();
  log(`${pagesAfterBreak === 2 ? 'PASS' : 'FAIL'} structure: page-break → page count 2 — measured ${pagesAfterBreak}`);

  s = await clickStatus('#blank-page');
  log(`${s === 'blankPage ok' ? 'PASS' : 'FAIL'} structure: blank-page status is exactly "blankPage ok" (the same engine op) — got ${JSON.stringify(s)}`);
  await page.waitForTimeout(250);
  const pagesAfterBlank = await pages();
  log(`${pagesAfterBlank === 3 ? 'PASS' : 'FAIL'} structure: blank-page → page count 3 — measured ${pagesAfterBlank}`);

  // ── insertTable (the module): picker → pick → the engine's fixed 2×2 ─────────────────────
  s = await keyStatus('ArrowLeft'); // collapse the selection (non-shift arrow clears the anchor)
  s = await keyStatus('End'); // stay in "gamma"'s line end
  await page.waitForTimeout(100);
  s = await keyStatus('Enter'); // a fresh paragraph after the cursor
  log(`${s === 'key Enter ok' ? 'PASS' : 'FAIL'} structure: Enter opened a fresh paragraph — status=${JSON.stringify(s)}`);

  const inkBefore = await ink();
  s = await clickStatus('#insert-table');
  log(`${s === 'insertTable: pick a size (the engine inserts a fixed 2×2)' ? 'PASS' : 'FAIL'} structure: #insert-table opens the picker and says so — got ${JSON.stringify(s)}`);
  const open = await page.evaluate(() => document.querySelector('#ops-structure')?.classList.contains('open'));
  log(`${open === true ? 'PASS' : 'FAIL'} structure: the picker panel (#ops-structure) is open — open=${open}`);
  const cells = await page.locator('#ops-structure .st-cell').count();
  log(`${cells === 64 ? 'PASS' : 'FAIL'} structure: the picker is an 8×8 grid (1..8 per axis) — measured ${cells} cells`);

  s = await clickStatus('#structure-cell-2-3'); // pick 2×3 — the engine has no size parameter
  log(`${s === 'insertTable ok (2×2)' ? 'PASS' : 'FAIL'} structure: a pick lands exactly "insertTable ok (2×2)" (the truth, not the picked 2×3) — got ${JSON.stringify(s)}`);
  const closed = await page.evaluate(() => !document.querySelector('#ops-structure')?.classList.contains('open'));
  log(`${closed === true ? 'PASS' : 'FAIL'} structure: the picker closes after a pick — open=${!closed}`);
  log(`XFAIL structure: the picked size is not honored — the engine's insert-table op takes no size (picked 2×3, the engine inserts a fixed 2×2, the status says 2×2)`);
  const parasA = Number(await page.evaluate(() => document.querySelector('#ops-structure')?.dataset.paras));
  log(`${parasA > 0 ? 'PASS' : 'FAIL'} structure: the engine returned a layout with laid-out paragraphs after pick 1 — data-paras=${parasA}`);
  const inkDelta = (await ink()) - inkBefore;
  if (inkDelta > 0) {
    log(`PASS structure: the table paints — new ink on the canvases (non-white pixel delta=${inkDelta})`);
  } else {
    log(`XFAIL structure: the table's cell borders are not drawn by the engine's canvas path (render_laid_out_page paints laid-out text only; measured non-white pixel delta=${inkDelta}) — the table is proven via the returned layout (data-paras) instead`);
  }

  // A SECOND 2×2 must add exactly 4 laid-out cell paragraphs — the biting engine probe:
  // data-paras is parsed from the layout JSON the op itself returned, so a dead op (no
  // update, or a no-op) shows as a delta of 0.
  s = await clickStatus('#insert-table'); // re-open the picker
  s = await clickStatus('#structure-cell-1-1');
  log(`${s === 'insertTable ok (2×2)' ? 'PASS' : 'FAIL'} structure: the second pick lands "insertTable ok (2×2)" — got ${JSON.stringify(s)}`);
  const parasB = Number(await page.evaluate(() => document.querySelector('#ops-structure')?.dataset.paras));
  const tableDelta = parasB - parasA;
  log(`${tableDelta === 4 ? 'PASS' : 'FAIL'} structure: a second 2×2 adds exactly 4 laid-out cell paragraphs (engine-returned layout) — measured ${parasA} → ${parasB} (delta ${tableDelta})`);

  if (errors.length) {
    log(`FAIL structure: no page errors — ${errors.join(' | ')}`);
  } else {
    log('PASS structure: no page errors');
  }

  await browser.close();
  if (failed) {
    console.log(`MODULE: ${failed} FAILED`);
  } else {
    console.log('MODULE OK');
  }
  process.exit(failed ? 1 : 0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});

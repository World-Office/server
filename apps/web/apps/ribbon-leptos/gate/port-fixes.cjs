// Gate probe for the port fixes (HIGHLIGHT-FIX):
//   1. Home > highlight-color dispatches: the click OPENS #ops-font in highlight mode (a distinct
//      status from text-color's — the sweep classified it NO-DISPATCH because both said "pick a
//      color"), the swatch applies `highlight` and the status is the gate/font.cjs contract
//      (`highlight ok (#ffff00 — stored, not rendered yet)` while highlighting is not rendered).
//   2. The Draw tab keeps the OO golden's ONE group row (groups-oo-golden.json measures draw
//      as one content row with the overflow behind the Mehr affordance at the OO width; the
//      1600px 4-column wrap this probe once asserted was neutralised in index.html to match
//      that golden). At 1600px all six groups fit the row; the Mehr owns narrow widths. The
//      other 10 tabs keep ONE row too (regression guard).
// Protocol: every FAIL line fails the gate; XFAIL lines (a gap measured in the run) do not count.
const { chromium } = require('@playwright/test');

let failed = 0;
const log = (m) => { console.log(m); if (m.startsWith('FAIL')) failed++; };

// The tab strip's 11 tabs, measured (tab-chart-design is when-gated to chartSelected and
// only mounts with a chart on the page — clicking it times out).
const TABS = ['home', 'draw', 'insert', 'file', 'layout', 'references', 'collaboration', 'protection', 'view', 'plugins', 'ai'];

// Tops (px, rounded) of the active tab's group containers, plus the panel's horizontal extent.
async function groupRows(page, tab) {
  await page.click(`[role=tab]#tab-${tab}`);
  await page.waitForSelector(`section.panel[data-tab="${tab}"] .group`, { timeout: 5000 });
  await page.waitForTimeout(60); // settle: the groups render in one reactive tick
  return page.$eval('section.panel', (panel) => {
    const pr = panel.getBoundingClientRect();
    const groups = [...panel.querySelectorAll('.group')].map((g) => {
      const r = g.getBoundingClientRect();
      return { top: Math.round(r.top), left: Math.round(r.left), right: Math.round(r.right), id: g.dataset.group };
    });
    const tops = [...new Set(groups.map((g) => g.top))];
    const perRow = tops.map((t) => groups.filter((g) => g.top === t).length);
    return {
      count: groups.length,
      rows: tops.length,
      perRow,
      maxRight: Math.max(...groups.map((g) => g.right)),
      panelRight: Math.round(pr.right),
      panelLeft: Math.round(pr.left),
      minLeft: Math.min(...groups.map((g) => g.left)),
      panelHeight: Math.round(pr.height),
      widths: groups.map((g) => g.right - g.left).join(','),
      ids: groups.map((g) => g.id).join(','),
    };
  });
}

async function run() {
  const url = process.argv[2];
  const browser = await chromium.launch();
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.split('\n')[0]));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));

  try {
    // common.sh sleeps 0.7 s after starting its static server; on a loaded machine that is not
    // always enough (ERR_CONNECTION_REFUSED) — retry the navigation for up to ~5 s, then fail.
    for (let attempt = 0; ; attempt++) {
      try {
        await page.goto(url, { waitUntil: 'networkidle' });
        break;
      } catch (e) {
        if (attempt >= 9) throw e;
        await new Promise((r) => setTimeout(r, 500));
      }
    }
    await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready');
    await page.evaluate(() => window.woSetEditMode(true));

    // ── 1. highlight-color dispatches ───────────────────────────────────────────────────────
    await page.click('[role=tab]#tab-home');
    await page.locator('.page').first().click();
    await page.keyboard.type('sample text');
    await page.waitForFunction(() => document.querySelector('#status').textContent === 'insert ok');
    await page.keyboard.press('Control+A');

    // The sweep's sequence: text-color first (its status becomes the `prev` the sweep compares
    // against), then highlight-color — the status MUST differ from text-color's, else the sweep
    // classifies it NO-DISPATCH however many panels open.
    await page.click('#text-color');
    await page.waitForSelector('#ops-font.open', { timeout: 3000 });
    const textColorStatus = await page.textContent('#status');
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => !document.querySelector('#ops-font.open'));
    await page.locator('.page').first().click({ position: { x: 60, y: 60 } });
    await page.keyboard.press('Control+A');

    await page.click('#highlight-color');
    const opened = await page.waitForSelector('#ops-font.open', { timeout: 3000 }).then(() => true, () => false);
    log(opened ? 'PASS highlight-color click opens #ops-font' : 'FAIL highlight-color click opens #ops-font — #ops-font has no class open 3000 ms after the click');
    await page.waitForTimeout(80); // settle: the status is written by the dispatch effect
    const highlightStatus = await page.textContent('#status');
    if (highlightStatus !== textColorStatus && /highlight/i.test(highlightStatus)) {
      log(`PASS highlight-color status differs from text-color — «${highlightStatus}» vs «${textColorStatus}»`);
    } else {
      log(`FAIL highlight-color status differs from text-color — «${highlightStatus}» vs «${textColorStatus}» (sweep would classify NO-DISPATCH)`);
    }
    const mode = await page.getAttribute('#ops-font', 'data-color');
    log(mode === 'highlight' ? 'PASS #ops-font is in highlight mode' : `FAIL #ops-font is in highlight mode — data-color=${mode}`);
    const yellowSwatch = await page.locator('#ops-font button[title="#ffff00"]').count();
    log(yellowSwatch === 1 ? 'PASS #ops-font shows the highlight swatches (#ffff00 present)' : `FAIL #ops-font shows the highlight swatches — ${yellowSwatch} swatches titled #ffff00`);

    await page.click('#ops-font button[title="#ffff00"]');
    await page.waitForFunction(() => document.querySelector('#status').textContent.startsWith('highlight ok (#ffff00'), null, { timeout: 5000 });
    const pickStatus = await page.textContent('#status');
    const rendered = pickStatus === 'highlight ok (#ffff00)'; // HIGHLIGHT-RENDER (campaign 2a): the exact ok text
    const stored = pickStatus === 'highlight ok (#ffff00 — stored, not rendered yet)';
    log(rendered || stored ? `PASS highlight pick status — «${pickStatus}»` : `FAIL highlight pick status — «${pickStatus}»`);
    const stillOpen = await page.locator('#ops-font.open').count();
    log(stillOpen === 0 ? 'PASS the pick closes #ops-font' : 'FAIL the pick closes #ops-font — still open');
    const fmt = await page.evaluate(() => JSON.parse(window.woProbe('runfmt')));
    // Engine truth: the probe reports the run ending at the caret (the text the highlight landed on).
    if (fmt.highlight === 'ffff00') {
      log('PASS highlight stored in the engine run — runfmt.highlight === "ffff00"');
    } else {
      log(`FAIL highlight stored in the engine run — runfmt ${JSON.stringify(fmt)}`);
    }
    const yellowPixels = await page.evaluate(() => {
      const c = document.querySelector('.page canvas');
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let count = 0;
      for (let i = 0; i < d.length; i += 4) {
        if (d[i] > 200 && d[i + 1] > 200 && d[i + 2] < 110) count++;
      }
      return count;
    });
    if (stored) {
      log(yellowPixels === 0 ? 'XFAIL highlight rendering — 0 yellow pixels (stored, not rendered yet)' : `FAIL highlight stored but ${yellowPixels} yellow pixels found`);
    } else if (rendered) {
      log(yellowPixels > 0 ? `PASS highlight rendering — ${yellowPixels} yellow pixels` : 'FAIL highlight rendering — 0 yellow pixels');
    }

    // ── 2. Draw keeps the OO golden's ONE group row; the other 10 tabs keep one row ──────────
    const draw = await groupRows(page, 'draw');
    log(`INFO Draw groups — widths ${draw.widths} px, tops per row ${draw.perRow.join('+')}, panel ${draw.panelLeft}..${draw.panelRight}`);
    if (draw.rows === 1) {
      log(`PASS Draw tab groups occupy the golden's 1 row — ${draw.count} groups on 1 top (${draw.ids})`);
    } else {
      log(`FAIL Draw tab groups occupy the golden's 1 row — measured ${draw.rows} distinct tops for ${draw.count} groups (${draw.ids})`);
    }
    if (draw.count === 6 && Math.max(...draw.perRow) === 6) {
      log(`PASS Draw row holds every group (nothing collapsed behind Mehr) — ${draw.count} groups, per row ${draw.perRow.join('+')}`);
    } else {
      log(`FAIL Draw row holds every group (nothing collapsed behind Mehr) — ${draw.count} groups, per row ${draw.perRow.join('+')}`);
    }
    if (draw.maxRight <= draw.panelRight + 1 && draw.minLeft >= draw.panelLeft - 1) {
      log(`PASS Draw groups fit the panel width — right ${draw.maxRight} <= panel right ${draw.panelRight}`);
    } else {
      log(`FAIL Draw groups fit the panel width — right ${draw.maxRight} vs panel right ${draw.panelRight}, left ${draw.minLeft} vs ${draw.panelLeft}`);
    }
    if (draw.panelHeight < 2 * 76) {
      log(`PASS Draw panel keeps the single-row height — ${draw.panelHeight} < ${2 * 76}`);
    } else {
      log(`FAIL Draw panel grew a second row — height ${draw.panelHeight} >= ${2 * 76}`);
    }

    for (const tab of TABS.filter((t) => t !== 'draw')) {
      const r = await groupRows(page, tab);
      if (r.count === 0) {
        log(`FAIL ${tab} tab keeps 1 row — no groups rendered`);
      } else if (r.rows === 1) {
        log(`PASS ${tab} tab keeps 1 row — ${r.count} groups on 1 top, height ${r.panelHeight}`);
      } else {
        log(`FAIL ${tab} tab keeps 1 row — measured ${r.rows} distinct tops for ${r.count} groups (per row ${r.perRow.join('+')})`);
      }
    }
  } catch (e) {
    log(`FAIL runtime error — ${e.message}`);
  } finally {
    await browser.close();
  }
  for (const m of errors) log(`FAIL page error — ${m}`);
}

run()
  .then(() => process.exit(failed ? 1 : 0))
  .catch((e) => { console.error(e); process.exit(1); });

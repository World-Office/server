#!/usr/bin/env node
/* wo-local-capture.cjs — capture the CURRENT leptos-port WO ribbon into the exact census
 * side-by-side shape (census.wo), so side-by-side-diff.py can score it against the committed
 * OnlyOffice golden WITHOUT the live demo page. Run the app yourself (trunk build + static
 * server) and point --url at it; the WO frame width is forced to the census width so the
 * geometry is comparable to the committed <tag> (demo827 = 827px).
 *
 * Usage:
 *   node census/wo-local-capture.cjs --url http://127.0.0.1:8944/ --out /tmp/wo-local --tag demo827-de-DE
 * Then:
 *   /usr/bin/python3 census/side-by-side-diff.py --dir /tmp/wo-local   (scores vs committed OO golden)
 */
const fs = require('fs');
const path = require('path');
const { chromium } = require('@playwright/test');
const argv = process.argv.slice(2);
const arg = (k, d) => (argv.includes(k) ? argv[argv.indexOf(k) + 1] : d);
const URL = arg('--url', 'http://127.0.0.1:8944/');
const OUT = path.resolve(arg('--out', '/tmp/wo-local'));
const TAG = arg('--tag', 'demo827-de-DE');
const GEO_W = 827; // census demo tag width (lib: side-by-side.cjs fixes WO frame to the demo's 827)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// OO ribbon tab key → labels the WO editor uses (de + en). Same table as side-by-side.cjs.
const TABS = [
  ['home', ['Startseite', 'Start', 'Home']],
  ['ins', ['Einfügen', 'Insert']],
  ['draw', ['Zeichnen', 'Draw']],
  ['layout', ['Layout']],
  ['links', ['Verweise', 'Referenzen', 'References']],
  ['review', ['Zusammenarbeit', 'Colaboration', 'Collaboration']],
  ['protect', ['Schutz', 'Protection']],
  ['view', ['Ansicht', 'View']],
  ['plugins', ['Plugins']],
  ['ai', ['AI']],
  ['charttab', ['Diagrammdesign', 'Chart Design']],
];
function dedupeTabText(t) { t = t.trim(); return t.length >= 2 && t.length % 2 === 0 && t.slice(0, t.length / 2) === t.slice(t.length / 2) ? t.slice(0, t.length / 2) : t; }
const BOX = `const box = (e) => { const r = e.getBoundingClientRect(); return { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) }; };`;

(async () => {
  fs.mkdirSync(OUT, { recursive: true });
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1900, height: 1150 }, locale: 'de-DE' });
  const page = await ctx.newPage();
  const errs = [];
  page.on('pageerror', (e) => errs.push(String(e.message).slice(0, 120)));
  await page.goto(URL, { waitUntil: 'networkidle', timeout: 60000 });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 60000 });
  await sleep(1500);

  // The yardstick is the formatter width the OO golden was captured at: force #toolbar to the
  // census width so group extents are comparable (the app is fluid; only the toolbar matters).
  await page.addStyleTag({ content: `#toolbar{width:${GEO_W}px !important}` });
  await sleep(500);

  const woTabs = await page.evaluate(`(() => { ${dedupeTabText.toString()} ${BOX}
    return [...document.querySelectorAll('[role=tab]')].filter((e) => e.offsetParent).map((e) => { const r = e.getBoundingClientRect(); return { label: dedupeTabText(e.textContent || ''), ...box(e) }; });
  })()`);

  const census = { engine: 'wo-editor', doc: 'Bericht.docx', locale: 'de-DE', capturedAt: new Date().toISOString(), viewport: { width: GEO_W, height: 874 }, tabbar: woTabs.map((t) => ({ label: t.label, x: t.x, y: t.y, w: t.w, h: t.h })), tabs: Object.fromEntries(TABS.map(([k, labels]) => [k, { label: (woTabs.find((t) => labels.includes(t.label)) || {}).label || null }])), geometry: {} };
  const groupsData = {};
  const stylesData = {};

  for (const [key, labels] of TABS) {
    const woTab = woTabs.find((t) => labels.includes(t.label));
    if (!woTab) { census.geometry[key] = { label: null, ribbon: [] }; continue; }
    const idx = woTabs.indexOf(woTab);
    await page.locator('[role=tab]').nth(idx).click();
    await sleep(300);
    const data = await page.evaluate(`(() => { ${BOX}
      const tabBottom = Math.max(...[...document.querySelectorAll('[role=tab]')].map((e) => e.getBoundingClientRect().bottom));
      const section = document.querySelector('section.ribbon-page.active') || document.querySelector('#toolbar section.panel');
      const pb = section ? section.getBoundingClientRect() : { top: tabBottom, bottom: tabBottom, left: 0, right: 0 };
      const tabSel = document.querySelector('[role=tab][aria-selected="true"]') || [ ...document.querySelectorAll('[role=tab]') ][0];
      const btns = [...document.querySelectorAll('button, [role=menuitem], select, input[type=checkbox][aria-label]')].filter((e) => e.offsetParent)
        .map((e) => ({ label: (e.getAttribute('aria-label') || e.title || e.textContent || '').trim().slice(0, 60), ...box(e) }))
        .filter((b) => b.label && b.y >= pb.top - 1 && b.y < pb.bottom && b.x >= pb.left - 1 && b.x < pb.right && !/^(Back|Save|Download As|Print|Protect|Info|Help|S)/i.test(b.label))
        .map(({ label, x, y, w, h }) => ({ label, x, y, w, h }));
      const groups = section ? [...section.children].filter((g) => g.getBoundingClientRect().width > 4).map((g) => { const caps = [...g.children].filter((c) => c.tagName === 'SPAN' || /caption|label/i.test(c.className || '')).map((c) => (c.textContent || '').trim()).filter(Boolean); return caps[0] || ''; }).filter(Boolean) : [];
      const panel = section ? box(section) : null;
      const act = tabSel || [ ...document.querySelectorAll('[role=tab]') ][0];
      const cs = (e) => { const s = getComputedStyle(e); return { font: s.fontFamily.split(',')[0].replace(/["']/g, ''), size: s.fontSize, weight: s.fontWeight, color: s.color }; };
      return { ribbon: btns, groups, panel, tabBottom, ribbonBottom: panel ? panel.y + panel.h : tabBottom, style: cs(act) }; })()`);
    census.geometry[key] = { label: woTab.label || null, ribbon: data.ribbon };
    groupsData[key] = { wo: { groups: data.groups, panel: data.panel, tabBottom: data.tabBottom } };
    stylesData[key] = { wo: data.style };
  }

  // ── SURFACES: right-click context menu + sidebars/dialogs that OO exposes ----
  const surfaces = await (async () => {
    const res = { contextmenu: null, sidebar: null, dialogs: [] };
    // 1) right-click the document area (canvas/page) and read any visible menu items
    try {
      const pageEl = await page.$('.page, #page, canvas').catch(() => null);
      if (pageEl) {
        const bx = await pageEl.boundingBox();
        if (bx) {
          await page.mouse.click(bx.x + bx.width * 0.5, bx.y + bx.height * 0.5, { button: 'right' });
          await sleep(700);
        }
      }
      res.contextmenu = await page.evaluate(() => {
        const out = [];
        for (const sel of ['#ctx-menu', '#contextMenu', '.ctx-menu', '[role=menu]', '.menu-popup', '.dropdown-menu']) {
          const els = [...document.querySelectorAll(sel)].filter((e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; });
          for (const e of els) {
            out.push({
              id: e.id || e.className,
              items: [...e.querySelectorAll('[role=menuitem], li, .menu-item, .context-item, [data-ctx], button')]
                .map((b) => (b.getAttribute('data-ctx') || b.getAttribute('title') || b.textContent || '').trim().slice(0, 50))
                .filter(Boolean).slice(0, 60),
            });
          }
        }
        return out;
      });
    } catch (e) { res.contextmenu = { error: String(e.message).slice(0, 120) }; }
    // 2) sidebars / fixed right or left panels
    try {
      res.sidebar = await page.evaluate(() => {
        const out = [];
        for (const sel of ['aside', '[class*=sidebar]', '[class*=side-panel]', '#rp-', '.rp-panel', '[class*=right-panel]', '.panel-left', '.panel-right']) {
          for (const e of document.querySelectorAll(sel)) {
            const r = e.getBoundingClientRect();
            if (r.width > 0 && r.height > 0) out.push({ sel, cls: String(e.className).slice(0, 50), w: Math.round(r.width), h: Math.round(r.height) });
          }
        }
        return out.slice(0, 10);
      });
    } catch (e) { res.sidebar = { error: String(e.message).slice(0, 120) }; }
    return res;
  })();
  census.surfaces = surfaces;

  fs.writeFileSync(path.join(OUT, 'wo.json'), JSON.stringify(census, null, 1));
  fs.writeFileSync(path.join(OUT, 'groups.json'), JSON.stringify({ tag: TAG, groups: groupsData }, null, 1));
  fs.writeFileSync(path.join(OUT, 'styles.json'), JSON.stringify({ tag: TAG, wo: Object.fromEntries(Object.entries(stylesData).map(([k, v]) => [k, v.wo])), oo: {} }, null, 1));
  console.log(`wrote ${OUT}/{wo,groups,styles}.json (tabs: ${Object.entries(census.geometry).filter(([, g]) => g.label).map(([k, g]) => `${k}=${g.ribbon.length}`).join(' ')})`);
  console.log(`pageerrors: ${errs.length}${errs.length ? ' — ' + errs.slice(0, 3).join(' ; ') : ''}`);
  await browser.close();
  if (errs.length) process.exit(2);
})().catch((e) => { console.error('wo-local-capture: crash', String(e.stack || e).split('\n').slice(0, 3).join(' | ')); process.exit(1); });

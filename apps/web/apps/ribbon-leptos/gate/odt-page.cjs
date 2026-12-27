// Gate probe for X6-PAGE: the page geometry rides the ODT lane — every page.*
// mutation the measured ODT drop register lost (23-row bucket, every row dropped
// exactly `raw_sect_pr`: pre-save "<w:sectPr>…pgSz…pgMar…" → reloaded null) must
// survive the CANONICAL save (serialize_document_to_odt → the saved .odt) through
// the app's own ?doc= reboot, with raw_sect_pr EQUAL to the pre-save string.
//
// THE LANE (plugins-ai.cjs's + backclose-roundtrip.cjs's, proven — never a write
// into the page): the gate serves dist/ ITSELF (no url arg → serve CRATE/dist) →
// boot index.html (#status ^(ready|engine) → woSetEditMode(true) → the '.page
// canvas' click 120,220 seeds typing) → per row: SET THE PAGE PROPS VIA THE
// APP'S OWN OPS — the trunk module's exports the dialogs themselves call
// (set_page_geometry / set_page_geometry_for_size / get_page_geometry, and the
// Columns dialog's apply_structure_op_with_value(handle, 'set-columns', JSON)) —
// then THE SAVE: import('/' + the dist .js) = the SAME cached trunk module
// index.html imports; the live handle DISCOVERED by dump_model(h) ===
// woProbe('model') scanning 1000..1200; serialize_document_to_odt(handle) = the
// exact wasm export the save path runs. THE SAVE IS A PURE READ: the '.page
// canvas' bitmap is snapped before and after the call INSIDE ONE JS TASK (no
// repaint can interleave) and must be identical. The bytes leave the page as
// base64 (never a bare Buffer inside the evaluate — a swallowed ReferenceError
// exhausts the handle scan) → dist/wo-odt-saved-<row>.odt → THE REBOOT:
// page.goto(?doc=wo-odt-saved-<row>.odt) through the app's own sniff+parse lane
// → the reloaded model's raw_sect_pr compared EXACTLY (string equality) to the
// pre-save string.
//
// THE ROWS (the floor is 6 — distinct geometries proving the leg):
//   us-letter, a3, landscape, custom-margins, two-column, a4.
// The exactness is the point: 1440 twips = 1 in = 2.54 cm must round-trip
// losslessly (the wo: sectPr children ride the page layout verbatim; the fo:
// cm attributes are the reader-facing mirror). Zero page errors tolerated.
//
// Usage: node gate/odt-page.cjs [baseUrl]   (no url: serves dist/ itself)
// Exit code is the gate result (one PAGE-OK per surviving geometry).

const fs = require('fs');
const path = require('path');
const { chromium } = require('@playwright/test');

const CRATE = path.resolve(__dirname, '..');
const DIST = path.join(CRATE, 'dist');
const MIME = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css',
  '.wasm': 'application/wasm', '.json': 'application/json',
  '.odt': 'application/vnd.oasis.opendocument.text', '.docx': 'application/octet-stream',
  '.png': 'image/png', '.svg': 'image/svg+xml', '.ico': 'image/x-icon',
};

const http = require('http');
const serve = http.createServer((req, res) => {
  let p = decodeURIComponent((req.url || '/').split('?')[0]);
  if (p === '/') p = '/index.html';
  const file = path.join(DIST, path.normalize(p).replace(/^([/\\])+/, ''));
  fs.readFile(file, (err, data) => {
    if (err) { res.writeHead(404); res.end('not found'); return; }
    res.writeHead(200, { 'Content-Type': MIME[path.extname(file)] || 'application/octet-stream' });
    res.end(data);
  });
});
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  if (!fs.existsSync(path.join(DIST, 'index.html'))) {
    console.error('odt-page: no dist/index.html — build first (scripts/build-word-wasm.sh dist)');
    process.exit(2);
  }
  await new Promise((r) => serve.listen(0, '127.0.0.1', r));
  const base = `http://127.0.0.1:${serve.address().port}`;
  const jsFile = fs.readdirSync(DIST).find((f) => f.endsWith('.js') && !f.endsWith('.config.js'));
  if (!jsFile) { console.error('odt-page: no trunk .js in dist/'); process.exit(2); }
  const bindingsUrl = '/' + jsFile;
  console.log(`odt-page: serving ${DIST} at ${base} — bindings ${bindingsUrl}`);

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} odt-page: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const browser = await chromium.launch();
  const page = await (await browser.newContext({ viewport: { width: 1600, height: 1200 } })).newPage();
  const errors = [];
  page.on('pageerror', (e) => { errors.push(String(e).slice(0, 200)); console.log(`pageError: ${String(e).slice(0, 160)}`); });
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text().slice(0, 200)));

  try {
    const boot = async (url) => {
      await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
      await page.waitForFunction(
        () => /^(ready|engine)/.test((document.getElementById('status') || {}).textContent || ''),
        null, { timeout: 45000 }
      );
      await page.evaluate(() => window.woSetEditMode(true));
      await sleep(400);
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 220 } });
      await sleep(250);
      await page.keyboard.type('page geometry lane', { delay: 4 });
      await sleep(350);
    };
    const model = async () => JSON.parse(await page.evaluate(() => window.woProbe('model')));

    // THE APP'S OWN OPS: the trunk-module exports the dialogs call. Applied on
    // the discovered live handle; the honest Err (a refused apply) surfaces here.
    const applyOp = (spec) => page.evaluate(async ({ url, spec }) => {
      const live = window.woProbe ? window.woProbe('model') : null;
      const m = await import(url);
      if (typeof m.dump_model !== 'function') return { error: 'bindings missing' };
      let handle = -1;
      for (let h = 1000; h <= 1200; h++) {
        try { if (m.dump_model(h) === live) { handle = h; break; } } catch (e) { /* not live */ }
      }
      if (handle < 0) return { error: 'no live handle matched woProbe("model")' };
      try {
        if (spec.kind === 'geometry') {
          m.set_page_geometry(handle, spec.w, spec.h, spec.t, spec.b, spec.l, spec.r);
        } else if (spec.kind === 'size') {
          m.set_page_geometry_for_size(handle, spec.size, spec.orient, spec.marginPt);
        } else if (spec.kind === 'columns') {
          m.apply_structure_op_with_value(handle, 'set-columns', spec.value, 'A4', 'portrait', 72);
        } else {
          return { error: 'unknown op kind ' + spec.kind };
        }
      } catch (e) {
        return { error: 'op failed: ' + String(e).slice(0, 160) };
      }
      let geo = null;
      try { geo = m.get_page_geometry(handle); } catch (e) { geo = null; }
      return { handle, geo, raw: (() => { try { return JSON.parse(m.dump_model(handle)).raw_sect_pr; } catch (e) { return null; } })() };
    }, { url: bindingsUrl, spec });

    // THE SAVE (one JS task: snap canvas → serialize_document_to_odt → snap
    // canvas — the pure-read proof cannot be interleaved by a repaint) + the
    // bytes out as base64.
    const saveViaOdt = () => page.evaluate(async (url) => {
      const live = window.woProbe ? window.woProbe('model') : null;
      const m = await import(url);
      if (typeof m.serialize_document_to_odt !== 'function' || typeof m.dump_model !== 'function')
        return { error: 'bindings missing serialize_document_to_odt' };
      let handle = -1;
      for (let h = 1000; h <= 1200; h++) {
        try { if (m.dump_model(h) === live) { handle = h; break; } } catch (e) { /* not live */ }
      }
      if (handle < 0) return { error: 'no live handle matched woProbe("model")' };
      const canvas = document.querySelector('.page canvas');
      const before = canvas ? canvas.toDataURL() : null;
      const bytes = m.serialize_document_to_odt(handle);
      const after = canvas ? canvas.toDataURL() : null;
      const b = new Uint8Array(bytes);
      let s = '';
      for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode.apply(null, b.subarray(i, i + 0x8000));
      return {
        handle, n: b.length, canvasIdentical: before !== null && before === after,
        pre: (() => { try { return JSON.parse(live).raw_sect_pr; } catch (e) { return null; } })(),
        b64: btoa(s),
        isZip: b.length > 4 && b[0] === 0x50 && b[1] === 0x4b,
      };
    }, bindingsUrl);

    // THE ROWS: the representative geometries (each through its own app op).
    const rows = [
      { name: 'us-letter', op: { kind: 'size', size: 'Letter', orient: 'portrait', marginPt: 72 } },
      { name: 'a3', op: { kind: 'size', size: 'A3', orient: 'portrait', marginPt: 72 } },
      { name: 'landscape', op: { kind: 'size', size: 'A4', orient: 'landscape', marginPt: 72 } },
      { name: 'custom-margins', op: { kind: 'geometry', w: 612, h: 792, t: 81, b: 54, l: 90, r: 108 } },
      { name: 'two-column', op: { kind: 'columns', value: '{"num":2,"space":720,"sep":false}' } },
      { name: 'a4', op: { kind: 'size', size: 'A4', orient: 'portrait', marginPt: 72 } },
    ];

    let okCount = 0;
    for (const row of rows) {
      console.log(`odt-page: row ${row.name} …`);
      await boot(base + '/index.html');
      const applied = await applyOp(row.op);
      if (applied.error) {
        console.log(`PAGE-FAIL ${row.name} — op lane: ${applied.error}`);
        failed++;
        continue;
      }
      const pre = applied.raw;
      const preOk = typeof pre === 'string' && pre.includes('<w:sectPr');
      const geoNote = applied.geo ? String(applied.geo).slice(0, 90) : 'n/a';
      check(`row ${row.name}: the op landed (pre-save raw_sect_pr is a sectPr)`, preOk,
        `geo=${geoNote} raw=${String(pre).slice(0, 110)}`);
      if (row.name === 'two-column') {
        check('row two-column: w:cols num="2" is in the pre-save sectPr', preOk && /<w:cols w:num="2"/.test(pre));
      }

      const saved = await saveViaOdt();
      if (saved.error) {
        console.log(`PAGE-FAIL ${row.name} — save lane: ${saved.error}`);
        failed++;
        continue;
      }
      check(`row ${row.name}: the save left the canvas bitmap-identical (pure read)`, saved.canvasIdentical,
        `handle=${saved.handle} bytes=${saved.n}`);
      check(`row ${row.name}: serialize_document_to_odt returned ODT bytes`, saved.isZip, `${saved.n} B`);

      const file = `wo-odt-saved-${row.name}.odt`;
      const bytes = Buffer.from(saved.b64, 'base64');
      fs.writeFileSync(path.join(DIST, file), bytes);
      check(`row ${row.name}: wrote dist/${file}`, fs.existsSync(path.join(DIST, file)) && bytes.length === saved.n);

      // THE REBOOT through the app's own parse lane.
      await boot(`${base}/index.html?doc=${file}`);
      const postRaw = await page.evaluate(async (url) => {
        const live = window.woProbe ? window.woProbe('model') : null;
        const m = await import(url);
        let handle = -1;
        for (let h = 1000; h <= 1200; h++) {
          try { if (m.dump_model(h) === live) { handle = h; break; } } catch (e) { /* not live */ }
        }
        if (handle < 0) return { error: 'no live handle matched woProbe("model")' };
        let raw = null;
        try { raw = JSON.parse(m.dump_model(handle)).raw_sect_pr; } catch (e) { raw = null; }
        return { handle, raw };
      }, bindingsUrl);
      if (postRaw.error) {
        console.log(`PAGE-FAIL ${row.name} — reboot lane: ${postRaw.error}`);
        failed++;
        continue;
      }
      const exact = postRaw.raw === pre;
      check(`row ${row.name}: raw_sect_pr survives the reboot EXACTLY`, exact,
        exact ? 'string equality holds' : `pre="${String(pre).slice(0, 160)}" post="${String(postRaw.raw).slice(0, 160)}"`);
      if (exact) {
        okCount++;
        console.log(`PAGE-OK ${row.name} — raw_sect_pr survives save/reboot byte-for-byte (${bytes.length} B saved, handle=${postRaw.handle})`);
      } else {
        console.log(`PAGE-FAIL ${row.name} — raw_sect_pr changed through the ODT lane`);
      }
    }

    check('zero page errors across the whole gate', errors.length === 0, errors.slice(0, 4).join(' | '));
    console.log(`odt-page: ${okCount}/${rows.length} page geometries survive (floor 6)`);
  } catch (e) {
    check('gate completed without a lane error', false, String(e).slice(0, 300));
  } finally {
    await browser.close();
    serve.close();
  }

  console.log(failed === 0 ? 'odt-page: ALL GREEN' : `odt-page: ${failed} FAIL`);
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => { console.error(e); process.exit(1); });

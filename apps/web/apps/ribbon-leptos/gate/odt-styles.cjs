// Gate probe for X6-STYLES: run/paragraph formatting rides the ODT lane —
// the 19 styles rows of the measured ODT drop register (wo-test-harness
// knowledge/ODT-PLANE.md §4) survive. THE FINDING, verbatim: "the probe's
// styled runs lose blocks[N].runs[M].bold/italic/underline/color/
// font_size/highlight/... → null on ODT reboot".
//
// THE LANE (odt-page.cjs's sibling, census-odt-acts.cjs's walk): the gate
// serves dist/ ITSELF (no url arg → serve CRATE/dist), copies the census's
// rich-fixture.docx next to index.html, boots ?doc=rich-fixture.docx
// (#status ^(ready|engine) → woSetEditMode(true) → the '.page canvas' click
// 120,220 → the census's SEED_TEXT typed → Control+a) → per row: SEED THE
// FORMATTING VIA THE APP'S OWN OPS — apply_formatting(handle, <the dialog's
// JSON>, …) is the exact trunk export the ribbon dialogs call (bold /
// italic / underline / textColor / highlight / fontSize / shading / borders
// / lineSpacing) — then THE SAVE: serialize_document_to_odt (live handle
// DISCOVERED by dump_model(h) === woProbe('model') scanning 1000..1200), a
// PURE READ (the '.page canvas' bitmap is snapped before and after the call
// INSIDE ONE JS TASK and must be identical) → dist/wo-odt-saved-<row>.odt →
// THE REBOOT: page.goto(?doc=…) through the app's own mimetype-sniff parse
// lane → the reloaded model compared with the census's OWN VERDICT GRAMMAR:
// every path the mutation changed (seed→post) must read back equal after the
// reboot — marker-only runs' character formatting, raw shadows, view-state
// chart flags normalized exactly like the census judge — AND the register's
// exact lost paths for the row must be among the survivors. STYLE-OK <row>
// per surviving row. Zero page errors tolerated.
//
// Usage: node gate/odt-styles.cjs [baseUrl]   (no url: serves dist/ itself)
// Exit code is the gate result.

const fs = require('fs');
const path = require('path');
const { chromium } = require('@playwright/test');

const CRATE = path.resolve(__dirname, '..');
const DIST = path.join(CRATE, 'dist');
const FIXTURE = path.join(CRATE, 'tests', 'fixture', 'rich-fixture.docx');
const SEED_TEXT = 'Persist probe alpha bravo charlie delta. Echo foxtrot golf hotel india.';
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

// ── the census's verdict grammar (the ONE judge — census-persist-acts.cjs) ──
const MARKER_FMT = /^(bold|italic|underline|all_caps|small_caps|strikethrough|double_strikethrough|color|highlight|font|font_size|font_size_cs|vertical_alignment)$/;
const RAW_SHADOW = /\.raw_(rpr|ppr|xml|flds)$/;
const RAW_XML = /(^|\.)(raw_sect_pr|footnotes_raw|endnotes_raw)$/;
const isAbsent = (v) => v === undefined || v === null;
const show = (v) => { const s = JSON.stringify(v); return s === undefined ? '«absent»' : (s.length > 90 ? s.slice(0, 87) + '…' : s); };

function flatten(v, prefix, out) {
  if (v === null || typeof v !== 'object') { out[prefix] = v; return; }
  if (Array.isArray(v)) {
    if (!v.length) out[prefix + '[/]'] = 0;
    v.forEach((x, i) => flatten(x, prefix + '[' + i + ']', out));
    return;
  }
  const keys = Object.keys(v);
  if (!keys.length) out[prefix + '{/}'] = 1;
  for (const k of keys) {
    flatten(v[k], prefix ? prefix + '.' + k : k, out);
  }
}

function flatOf(m) {
  let v;
  try { v = JSON.parse(m); } catch (e) { return null; }
  const out = {};
  const walkBlocks = (blocks, prefix) => {
    (blocks || []).forEach((b, bi) => {
      const bp = prefix + '[' + bi + ']';
      const bb = { ...b };
      delete bb.runs;
      flatten(bb, bp, out);
      if (!Array.isArray(b.runs)) return;
      b.runs.forEach((r, ri) => {
        const rp = bp + '.runs[' + ri + ']';
        const markerOnly = r && r.text === '' && (r.field || r.comment_anchor || r.footnote_rid || r.bookmark);
        for (const k of Object.keys(r)) {
          // (b) character formatting on marker-only runs — formatting with
          // no text to act on (the census's normalization, verbatim).
          if (markerOnly && MARKER_FMT.test(k)) continue;
          flatten(r[k], rp + '.' + k, out);
        }
      });
    });
  };
  const top = { ...v };
  delete top.blocks;
  walkBlocks(v.blocks, 'blocks');
  if (Array.isArray(top.comment_anchors)) { out.comment_anchors = top.comment_anchors.map((x) => JSON.stringify(x)).sort(); delete top.comment_anchors; }
  if (top.header && typeof top.header === 'object') { const h = { ...top.header }; delete h.blocks; walkBlocks((top.header.blocks || []), 'header.blocks'); flatten(h, 'header', out); delete top.header; }
  if (top.footer && typeof top.footer === 'object') { const f = { ...top.footer }; delete f.blocks; walkBlocks((top.footer.blocks || []), 'footer.blocks'); flatten(f, 'footer', out); delete top.footer; }
  // (a) the chart selection flag is view state.
  if (Array.isArray(top.charts)) { top.charts = top.charts.map((c) => { if (c && 'selected' in c) { const cc = { ...c }; delete cc.selected; return cc; } return c; }); }
  flatten(top, '', out);
  return out;
}

// changed = seed→post paths (minus raw shadows); lost = the changed paths
// the reloaded model does not carry (raw XML compared semantically, sets as
// sets — the census judge's rules, verbatim).
function normXml(s) {
  const t = String(s).replace(/>\s+</g, '><').trim();
  return t.replace(/<([^\s/>]+)([^>]*)\/?>/g, (mt, name, attrs) => {
    const list = [];
    const re = /([\w:.-]+)="([^"]*)"/g;
    let mm;
    while ((mm = re.exec(attrs))) if (!/^r:id$|^w:rsid/i.test(mm[1])) list.push(mm[1] + '="' + mm[2] + '"');
    list.sort();
    return '<' + name + (list.length ? ' ' + list.join(' ') + '>' : '>');
  });
}

function judge(seedF, postF, reloadF) {
  const a = seedF, b = postF, c = reloadF;
  const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
  const changed = [], lost = [];
  for (const k of keys) {
    const va = a[k], vb = b[k];
    if (JSON.stringify(va) === JSON.stringify(vb)) continue;
    if (RAW_SHADOW.test(k)) continue;
    changed.push({ path: k, before: va, after: vb });
    const vc = c[k];
    if (JSON.stringify(vc) === JSON.stringify(vb)) continue;
    if (RAW_XML.test(k) && typeof vb === 'string' && typeof vc === 'string' && normXml(vb) === normXml(vc)) continue;
    if (Array.isArray(vb) && Array.isArray(vc) && JSON.stringify([...vb].sort()) === JSON.stringify([...vc].sort())) continue;
    lost.push({ path: k, preSave: vb, reloaded: isAbsent(vc) ? null : vc });
  }
  return { changed, lost };
}

// ── the rows: THE REGISTER's exact lost paths per row (ODT-PLANE.md §4;
//    the shortcut.* rows measure the six run classes, the formatting.* rows
//    reuse them). The general changed-path rule is the verdict; the
//    register's paths are the named floor each row must carry.
const REG_RUN_IDX = ['blocks[0].runs[1].', 'blocks[1].runs[3].', 'blocks[7].runs[1].'];
const REG_ALL_BLOCKS = [0, 1, 2, 3, 4, 5, 6, 7].map((n) => `blocks[${n}].`);
const rows = [
  { name: 'bold', op: { bold: true }, register: REG_RUN_IDX.map((p) => p + 'bold') },
  { name: 'italic', op: { italic: true }, register: REG_RUN_IDX.map((p) => p + 'italic') },
  { name: 'underline', op: { underline: 'single' }, register: REG_RUN_IDX.map((p) => p + 'underline') },
  { name: 'font-color', op: { textColor: '#000000' }, register: REG_RUN_IDX.map((p) => p + 'color') },
  { name: 'highlight-color', op: { highlight: '#FFFF00' }, register: [...REG_RUN_IDX.map((p) => p + 'highlight'), ...[2, 3, 4, 5, 6].map((n) => `blocks[${n}].runs[0].highlight`)] },
  { name: 'font-size', op: { fontSize: 28 }, register: REG_RUN_IDX.map((p) => p + 'font_size') },
  { name: 'shading', op: { shading: '#d9d9d9' }, register: REG_ALL_BLOCKS.map((p) => p + 'properties.shading') },
  { name: 'borders', op: { borders: 'box' }, register: ['bottom', 'left'].flatMap((s) => ['color', 'size', 'space', 'style'].map((f) => `blocks[0].properties.borders.${s}.${f}`)) },
  { name: 'line-spacing', op: { lineSpacing: 360 }, register: REG_ALL_BLOCKS.map((p) => p + 'properties.spacing_line') },
];

(async () => {
  if (!fs.existsSync(path.join(DIST, 'index.html'))) {
    console.error('odt-styles: no dist/index.html — build first (scripts/build-word-wasm.sh dist)');
    process.exit(2);
  }
  if (fs.existsSync(FIXTURE)) fs.copyFileSync(FIXTURE, path.join(DIST, 'rich-fixture.docx'));
  await new Promise((r) => serve.listen(0, '127.0.0.1', r));
  const base = `http://127.0.0.1:${serve.address().port}`;
  const jsFile = fs.readdirSync(DIST).find((f) => f.endsWith('.js') && !f.endsWith('.config.js'));
  if (!jsFile) { console.error('odt-styles: no trunk .js in dist/'); process.exit(2); }
  const bindingsUrl = '/' + jsFile;
  console.log(`odt-styles: serving ${DIST} at ${base} — bindings ${bindingsUrl}`);

  let failed = 0;
  const check = (name, ok, detail = '') => {
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} odt-styles: ${name}${detail ? ' — ' + detail : ''}`);
  };

  const browser = await chromium.launch();
  const page = await (await browser.newContext({ viewport: { width: 1600, height: 1200 } })).newPage();
  const errors = [];
  page.on('pageerror', (e) => { errors.push(String(e).slice(0, 200)); console.log(`pageError: ${String(e).slice(0, 160)}`); });
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text().slice(0, 200)));

  const waitReady = () => page.waitForFunction(
    () => /^(ready|engine)/.test((document.getElementById('status') || {}).textContent || ''),
    null, { timeout: 45000 }
  );

  const bootFixture = async () => {
    await page.goto(`${base}/index.html?doc=rich-fixture.docx`, { waitUntil: 'domcontentloaded', timeout: 45000 });
    await waitReady();
    await page.evaluate(() => window.woSetEditMode(true));
    await sleep(400);
    const seed = async (text) => {
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 220 } });
      await sleep(250);
      await page.keyboard.type(text, { delay: 3 });
      await sleep(500);
    };
    await seed(SEED_TEXT);
    await page.keyboard.press('Control+a');
    await sleep(250);
  };

  const bootSaved = async (name) => {
    await page.goto(`${base}/index.html?doc=${name}`, { waitUntil: 'domcontentloaded', timeout: 45000 });
    await waitReady();
    await page.evaluate(() => window.woSetEditMode(true));
    await sleep(400);
  };

  const liveHandle = () => page.evaluate(async (url) => {
    const live = window.woProbe ? window.woProbe('model') : null;
    const m = await import(url);
    if (typeof m.dump_model !== 'function') return { error: 'bindings missing' };
    for (let h = 1000; h <= 1200; h++) {
      try { if (m.dump_model(h) === live) return { handle: h }; } catch (e) { /* not live */ }
    }
    return { error: 'no live handle matched woProbe("model")' };
  }, bindingsUrl);

  const model = () => page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));

  const applyOp = (spec) => page.evaluate(async ({ url, spec }) => {
    const m = await import(url);
    if (typeof m.apply_formatting !== 'function') return { error: 'bindings missing apply_formatting' };
    let handle = -1;
    const live = window.woProbe ? window.woProbe('model') : null;
    for (let h = 1000; h <= 1200; h++) {
      try { if (m.dump_model(h) === live) { handle = h; break; } } catch (e) { /* not live */ }
    }
    if (handle < 0) return { error: 'no live handle matched woProbe("model")' };
    try {
      m.apply_formatting(handle, JSON.stringify(spec), 'A4', 'portrait', 72);
    } catch (e) {
      return { error: 'apply_formatting failed: ' + String(e).slice(0, 160) };
    }
    return { handle };
  }, { url: bindingsUrl, spec });

  // THE SAVE (one JS task: snap canvas → serialize_document_to_odt → snap
  // canvas — the pure-read proof cannot be interleaved by a repaint).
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
      b64: btoa(s),
      isZip: b.length > 4 && b[0] === 0x50 && b[1] === 0x4b,
    };
  }, bindingsUrl);

  let okCount = 0;
  try {
    for (const row of rows) {
      console.log(`odt-styles: row ${row.name} …`);
      await bootFixture();

      const preOpModel = await model();
      const applied = await applyOp(row.op);
      if (applied.error) {
        console.log(`STYLE-FAIL ${row.name} — op lane: ${applied.error}`);
        failed++;
        continue;
      }
      await sleep(250);
      const postModel = await model();
      const fSeedReal = flatOf(preOpModel);
      const fPostReal = flatOf(postModel);

      const saved = await saveViaOdt();
      if (saved.error) {
        console.log(`STYLE-FAIL ${row.name} — save lane: ${saved.error}`);
        failed++;
        continue;
      }
      check(`row ${row.name}: the save left the canvas bitmap-identical (pure read)`, saved.canvasIdentical,
        `handle=${saved.handle} bytes=${saved.n}`);
      check(`row ${row.name}: serialize_document_to_odt returned ODT bytes`, saved.isZip, `${saved.n} B`);

      const file = `wo-odt-saved-${row.name}.odt`;
      const bytes = Buffer.from(saved.b64, 'base64');
      fs.writeFileSync(path.join(DIST, file), bytes);

      // THE REBOOT through the app's own parse lane.
      await bootSaved(file);
      const reloadedModel = await model();
      const fReload = flatOf(reloadedModel);
      if (!fSeedReal || !fPostReal || !fReload) {
        console.log(`STYLE-FAIL ${row.name} — a model read did not parse`);
        failed++;
        continue;
      }
      const J = judge(fSeedReal, fPostReal, fReload);
      const mutated = J.changed.length > 0;
      const registerLost = row.register
        .filter((p) => p in fPostReal)
        .filter((p) => JSON.stringify(fReload[p]) !== JSON.stringify(fPostReal[p]));
      const ok = mutated && J.lost.length === 0 && registerLost.length === 0;
      if (ok) {
        okCount++;
        console.log(`STYLE-OK ${row.name} — the reloaded model carries EVERY changed path equal to the pre-save model (${J.changed.length} path(s) re-read; the register's ${row.register.length} lost path(s) ${row.register.filter((p) => p in fPostReal).length} present, all equal)`);
      } else {
        const q = (registerLost.length ? registerLost : J.lost.slice(0, 3).map((p) => p.path))
          .slice(0, 4)
          .map((p) => `${p}: pre-save ${show(fPostReal[p])} → reloaded ${show(fReload[p])}`)
          .join(' | ');
        console.log(`STYLE-FAIL ${row.name} — mutated=${mutated} lostPaths=${J.lost.length} registerLost=${registerLost.length} — ${q}${J.lost.length && !registerLost.length ? ' | first: ' + J.lost[0].path + ': pre-save ' + show(J.lost[0].preSave) + ' → reloaded ' + show(J.lost[0].reloaded) : ''}`);
        failed++;
      }
    }

    check('zero page errors across the whole gate', errors.length === 0, errors.slice(0, 4).join(' | '));
    console.log(`odt-styles: ${okCount}/${rows.length} style rows survive (floor 6)`);
  } catch (e) {
    check('gate completed without a lane error', false, String(e).slice(0, 300));
  } finally {
    await browser.close();
    serve.close();
  }

  console.log(failed === 0 ? 'odt-styles: ALL GREEN' : `odt-styles: ${failed} FAIL`);
  process.exit(failed === 0 ? 0 : 1);
})().catch((e) => { console.error(e); process.exit(1); });

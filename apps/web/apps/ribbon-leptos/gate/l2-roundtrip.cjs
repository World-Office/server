// Gate probe for X2-WIRE: the L2 walk's "lost" rows (census/census/census-l2-acts.json —
// the terminal census's ops that ACT, whose mutation dropped on the docx round-trip; the
// defer-x3 rows insert.shape / insert.smartart are the X3 campaign's, not judged here),
// each driven through ITS OWN control, saved through the app's own save lane, rebooted
// through the app's own ?doc= boot, and judged on the reloaded model.
//
// THE LANE (census-l2-acts.cjs's, backclose-roundtrip.cjs's house style — never a write
// into the page):
//   boot ?doc=rich-fixture.docx (#status ^(ready|engine) → woSetEditMode(true) → the
//   '.page canvas' click) → seed shape2 (the INSERT tab's #insert-shape ×2 — the engine's
//   insert convention selects the shape it just drew, so the FRONT-most is the op target)
//   → the row's OWN affordance (the Layout tab's #send-backward prep, then #bring-forward
//   / #send-backward — the z-order bubble swap of DocxBody::shapes) → THE SAVE:
//   import('/' + the dist .js) = the SAME cached trunk module index.html imports; the live
//   handle DISCOVERED by dump_model(h) === woProbe('model') scanning 1000..1200;
//   serialize_document(handle) = the exact wasm export Doc::to_docx that saveFileDocx runs
//   (a pure read) → the bytes land in dist/<saved>.docx → THE REBOOT: page.goto(?doc=
//   <saved>) through the app's own parse lane → the reloaded model's shape tree compared
//   to the pre-save one.
//
// THE VERDICT per row: SURVIVE-OK when the control MUTATED the live model's shape tree AND
// the reloaded model carries exactly that tree. The read is the tree's document content —
// type, extent, anchored position (float), fill, wrap — in z-order (a later entry draws in
// front). The shapes' `selected` flag is VIEW STATE (the census's chart-selected precedent:
// no OOXML markup carries a selection, Word reopens nothing selected) and is never
// asserted. Anything else is SURVIVE-FAIL with the pre-save → reloaded trees quoted. The
// two lane controls print CONTROL-OK/CONTROL-FAIL (never counted): session-drawn shapes
// with NO save are dropped by a bare reload (persistence comes from the file); typed text
// through the save lane survives.
//
// RED on the pre-X2-WIRE build for both rows: the writer re-emitted only shapes with a
// captured verbatim subtree and every session-drawn shape has none — both rows saved the
// IDENTICAL package (sha 659116b95470a361, census-measured) with no drawing at all. GREEN
// after X2-WIRE's generated-anchor writer. Exit code is the gate result.
//
// Usage: node gate/l2-roundtrip.cjs [baseUrl]   (no url: serves dist/ itself)
// Env:   L2_PORT pins the static-serve port (default: a free one), L2_ONLY=row[,row] runs a
//        subset (controls always run unless L2_ONLY is set).
const fs = require('fs');
const path = require('path');
const net = require('net');
const { spawn } = require('child_process');
const { createHash } = require('crypto');
const { inflateRawSync } = require('zlib');

const CRATE = path.resolve(__dirname, '..');
const DIST = path.join(CRATE, 'dist');
const FIXTURE = path.join(CRATE, 'tests', 'fixture', 'rich-fixture.docx');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const VIEWPORT = { width: 1600, height: 1400 }; // the ctx2 finding: panels overflow at 1000px
const SEED_TEXT = 'L2 roundtrip probe alpha bravo charlie delta.';
const ONLY = (process.env.L2_ONLY || '').split(',').map((s) => s.trim()).filter(Boolean);

// ── the saved package's part reader (the probe's minimal ZIP reader — no new dependency) ──
function zipEntry(buf, name) {
  const u16 = (o) => buf.readUInt16LE(o), u32 = (o) => buf.readUInt32LE(o);
  let eocd = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65557); i--)
    if (u32(i) === 0x06054b50) { eocd = i; break; }
  if (eocd < 0) throw new Error('no EOCD — not a zip');
  const count = u16(eocd + 10), cdOff = u32(eocd + 16);
  let p = cdOff;
  for (let i = 0; i < count; i++) {
    const method = u16(p + 10), csize = u32(p + 20);
    const nlen = u16(p + 28), xlen = u16(p + 30), clen = u16(p + 32), loff = u32(p + 42);
    const n = buf.toString('utf8', p + 46, p + 46 + nlen);
    if (n === name) {
      const start = loff + 30 + u16(loff + 26) + u16(loff + 28);
      const raw = buf.subarray(start, start + csize);
      return method === 0 ? raw : method === 8 ? inflateRawSync(raw) : null;
    }
    p += 46 + nlen + xlen + clen;
  }
  return null;
}
const sha256 = (buf) => createHash('sha256').update(buf).digest('hex').slice(0, 16);

// ── the subjects: the L2 census's lost rows, each with its own control and its state read ──
// step DSL (the probe's): T tab · C click #id (first visible twin).
const T = (tab) => ({ tab });
const C = (id) => ({ click: id });
// The read: the shape tree's document content in z-order. `selected` is view state —
// excluded here BY NAME (the census's own normalization for charts[].selected), never
// silently: the tree comparison is the mutation the z-order ops make.
const shapesTree = (m) => (m.shapes || []).map((s) => ({
  type: s.shape_type, w: s.width_emu, h: s.height_emu,
  float: s.float ? { x: s.float.offset_x, y: s.float.offset_y } : null,
  fill: s.fill === undefined ? null : s.fill,
  wrap: s.wrap_mode === undefined ? null : s.wrap_mode,
}));
const text = (m) => (m.blocks || []).map((b) => ((b || {}).runs || []).map((r) => r.text || '').join('')).join('\n');

const SUBJECTS = [
  { key: 'page.bring-forward', prep: [T('layout'), C('send-backward')], steps: [T('layout'), C('bring-forward')],
    note: 'seeded 2 shapes — the insert convention selects the FRONT-most; the prep send-backward gives it a neighbour behind it' },
  { key: 'page.send-backward', prep: null, steps: [T('layout'), C('send-backward')],
    note: 'seeded 2 shapes — the insert convention selects the FRONT-most, so send-backward has a neighbour to swap with' },
];

(async () => {
  // ── the local dist: served here on a PICKED port unless a base url was given ──
  let base = process.argv[2] || '';
  let srv = null;
  if (!base) {
    if (!fs.existsSync(path.join(DIST, 'index.html'))) { console.error('l2: no dist/index.html — build first'); process.exit(2); }
    const fixtureName = path.basename(FIXTURE);
    fs.copyFileSync(FIXTURE, path.join(DIST, fixtureName));
    const port = parseInt(process.env.L2_PORT || '0', 10) || await new Promise((res) => {
      const s = net.createServer();
      s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => res(p)); });
    });
    srv = spawn('/usr/bin/python3', ['-m', 'http.server', String(port), '--bind', '127.0.0.1', '--directory', DIST], { stdio: 'ignore' });
    base = 'http://127.0.0.1:' + port + '/';
    for (let i = 0; i < 40; i++) {
      await sleep(250);
      if (await new Promise((res) => { const rq = require('http').get(base, (r) => { r.resume(); res(r.statusCode === 200); }); rq.on('error', () => res(false)); })) break;
    }
  }
  base = base.replace(/\/?$/, '/');
  const jsFile = fs.readdirSync(DIST).find((f) => f.endsWith('.js') && !f.endsWith('.config.js'));
  if (!jsFile) { console.error('l2: no trunk .js in dist/'); process.exit(2); }
  const bindingsUrl = '/' + jsFile;
  const FIX_URL = base + '?doc=' + path.basename(FIXTURE);
  console.log('l2: serving ' + DIST + ' at ' + base + ' (bindings ' + bindingsUrl + ')');

  const { chromium } = require('@playwright/test');
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: VIEWPORT });
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e).slice(0, 160)));
  const results = [];
  try {
    // ── reads ──
    const model = async () => JSON.parse(await page.evaluate(() => window.woProbe('model')));
    const status = () => page.evaluate(() => (document.getElementById('status') || {}).textContent || '');
    const settle = async () => {
      let s = await status();
      for (let i = 0; i < 8; i++) { await sleep(250); const s2 = await status(); if (s2 === s) return s; s = s2; }
      return s;
    };
    const waitReady = () => page.waitForFunction(() => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); }, { timeout: 45000 });
    const boot = async (url) => {
      await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
      await waitReady();
      await page.evaluate(() => window.woSetEditMode(true));
      await sleep(500);
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 220 } });
      await sleep(250);
      await settle();
    };
    // ── DOM helpers (the probe's: the first VISIBLE twin of an id) ──
    const esc = (id) => id.replace(/^#/, '').replace(/(:|\.|\[|\]|\/|#)/g, '\\$1');
    const clickId = async (id) => {
      const loc = page.locator('#' + esc(id));
      const n = await loc.count();
      for (let i = 0; i < n; i++) {
        const el = loc.nth(i);
        if (!(await el.isVisible().catch(() => false))) continue;
        try { await el.click({ timeout: 4000 }); return true; } catch (e) { /* clipped twin */ }
      }
      return false;
    };
    const ensureTab = async (tab) => {
      if (!(await page.locator('#tab-' + tab).count())) return false;
      const cur = await page.evaluate(() => (document.querySelector('section[role=tabpanel]') || {}).getAttribute('data-tab') || '');
      if (cur !== tab) { await page.locator('#tab-' + tab).click(); await sleep(400); }
      return true;
    };
    const seedText = async () => {
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 220 } });
      await sleep(250);
      await page.keyboard.type(SEED_TEXT, { delay: 3 });
      await sleep(500);
    };
    const seedShapes = async (n) => {
      // #insert-shape lives on the INSERT tab; each click inserts one rect and (the engine's
      // insert convention) selects it — the census's shape2 seed.
      await ensureTab('insert');
      for (let i = 0; i < n; i++) { await clickId('insert-shape'); await sleep(700); }
      await ensureTab('layout');
    };
    // ── THE SAVE (the probe's lane): the app's own module, the live handle discovered ──
    const saveBytes = () => page.evaluate(async (url) => {
      const live = window.woProbe ? window.woProbe('model') : null;
      const m = await import(url);
      if (typeof m.serialize_document !== 'function' || typeof m.dump_model !== 'function')
        return { error: 'bindings missing (module exports ' + Object.keys(m).length + ')' };
      let handle = -1;
      for (let h = 1000; h < 1200; h++) {
        try { if (m.dump_model(h) === live) { handle = h; break; } } catch (e) { /* not a live handle */ }
      }
      if (handle < 0) return { error: 'no live handle matched woProbe("model")' };
      const t0 = performance.now();
      const bytes = m.serialize_document(handle);
      const ms = Math.round(performance.now() - t0);
      const b = new Uint8Array(bytes);
      let s = '';
      for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode.apply(null, b.subarray(i, i + 0x8000));
      return { b64: btoa(s), ms, n: b.length, handle };
    }, bindingsUrl);
    const bitmap = () => page.evaluate(() => { const c = document.querySelector('.page canvas'); return c ? c.toDataURL('image/png') : ''; });
    const saveTo = async (name) => {
      const pngBefore = await bitmap();
      const sb = await saveBytes();
      if (sb.error) throw new Error('save lane: ' + sb.error);
      const bytes = Buffer.from(sb.b64, 'base64');
      if (bytes.length !== sb.n || bytes.length < 100) throw new Error('save produced ' + sb.n + ' bytes');
      fs.writeFileSync(path.join(DIST, name), bytes);
      const docXml = zipEntry(bytes, 'word/document.xml');
      const docStr = docXml ? docXml.toString('utf8') : '';
      return { name, bytes, ms: sb.ms, handle: sb.handle, seamIsRead: (await bitmap()) === pngBefore,
        anchors: (docStr.match(/<wp:anchor /g) || []).length, carriesShape: docStr.includes('wps:wsp') };
    };

    // ── CONTROL 1: session-drawn shapes with NO save are dropped by a bare reload ──
    if (!ONLY.length) {
      await boot(FIX_URL);
      await seedShapes(2);
      const seeded = await model();
      await boot(FIX_URL);
      const bare = await model();
      const ok = shapesTree(seeded).length === 2 && shapesTree(bare).length === 0;
      console.log(`${ok ? 'CONTROL-OK' : 'CONTROL-FAIL'} control.pure-reload — 2 session-drawn shapes, NO save, bare ?doc reload: ${ok ? 'dropped (persistence comes from the saved file)' : 'UNEXPECTED: seeded=' + shapesTree(seeded).length + ' bare=' + shapesTree(bare).length}`);
      results.push({ key: 'control.pure-reload', ok });
      // ── CONTROL 2: typed text THROUGH the save lane survives ──
      await boot(FIX_URL);
      await seedText();
      const before = await model();
      const sv = await saveTo('l2-saved-control.seed.docx');
      await boot(base + '?doc=' + sv.name);
      const after = await model();
      const ok2 = text(after).includes(SEED_TEXT) && text(before).includes(SEED_TEXT);
      console.log(`${ok2 ? 'CONTROL-OK' : 'CONTROL-FAIL'} control.seed-roundtrip — typed text → save → ?doc=<saved>: ${ok2 ? 'the seed survives (' + sv.bytes.length + ' B, save ' + (sv.seamIsRead ? 'a pure read' : 'CHANGED THE CANVAS?!') + ')' : 'the lane itself lost the text'}`);
      results.push({ key: 'control.seed-roundtrip', ok: ok2 });
    }

    // ── the subjects ──
    for (const subject of SUBJECTS) {
      if (ONLY.length && !ONLY.includes(subject.key)) continue;
      const acts = [];
      try {
        await boot(FIX_URL);
        await seedShapes(2);
        for (const st of subject.prep || []) {
          if (st.tab) { await ensureTab(st.tab); acts.push('tab:' + st.tab); }
          else if (st.click) { const r = await clickId(st.click); acts.push('prep click #' + st.click + (r ? '' : ' (NOT clicked)')); if (r) await sleep(450); }
        }
        // The census's baseline: AFTER the prep (the prep gives the selected front shape a
        // neighbour behind it; the diff baseline is the tree the row's own act starts from).
        const mSeed = await model();
        const s0 = await settle();
        for (const st of subject.steps) {
          if (st.tab) { await ensureTab(st.tab); acts.push('tab:' + st.tab); }
          else if (st.click) { const r = await clickId(st.click); acts.push('click #' + st.click + (r ? '' : ' (NOT clicked)')); if (r) await sleep(450); }
        }
        const s1 = await settle();
        const mPost = await model();
        const vSeed = JSON.stringify(shapesTree(mSeed));
        const vPost = JSON.stringify(shapesTree(mPost));
        const mutated = vPost !== vSeed;
        const safe = subject.key.replace(/[^a-z0-9.-]/gi, '_');
        const saved = await saveTo('l2-saved-' + safe + '.docx');
        await boot(base + '?doc=' + saved.name);
        const s2 = await settle();
        const mReload = await model();
        const vReload = JSON.stringify(shapesTree(mReload));
        const carried = vReload === vPost;
        const ok = mutated && carried && saved.carriesShape;
        const show = (v) => (v.length > 200 ? v.slice(0, 197) + '…' : v);
        console.log(`${ok ? 'SURVIVE-OK' : 'SURVIVE-FAIL'} ${subject.key} — ${acts.join('; ')} — status '${s1}' — ${mutated ? 'the z-order mutated' : 'NOT MUTATED (seed ' + vSeed.length + ' B → post ' + vPost.length + ' B)'}; saved package ${saved.bytes.length} B, sha ${sha256(saved.bytes)}, ${saved.anchors} wp:anchor(s), ${saved.carriesShape ? 'carries the generated wps:wsp drawings' : 'DOES NOT CARRY the shape drawings'}, handle ${saved.handle}, save ${saved.seamIsRead ? 'a pure read' : 'CHANGED THE CANVAS?!'}; reloaded status '${s2}'` +
          (ok ? ` — ${subject.note}: the reloaded tree carries exactly the swapped z-order ${show(vPost)}`
              : ` — pre-save ${show(vPost)} → reloaded ${show(vReload)}`));
        results.push({ key: subject.key, ok, mutated, carried, carriesShape: saved.carriesShape, preSave: vPost, reloaded: vReload, acts, status: { pre: s0, post: s1, reloaded: s2 }, saved: { name: saved.name, bytes: saved.bytes.length, sha256: sha256(saved.bytes), anchors: saved.anchors } });
      } catch (e) {
        console.log(`SURVIVE-FAIL ${subject.key} — ${acts.join('; ')} — PROBE ERROR ${String(e && e.message ? e.message : e).slice(0, 200)}`);
        results.push({ key: subject.key, ok: false, error: String(e && e.stack ? e.stack : e).slice(0, 600), acts });
      }
    }
    if (errors.length) console.log('NOTE page errors: ' + errors.join(' | '));
    fs.writeFileSync(path.join(DIST, 'l2-roundtrip-results.json'), JSON.stringify({ at: new Date().toISOString(), via: 'gate/l2-roundtrip.cjs (local dist)', results }, null, 1));
    const green = results.filter((r) => r.ok && !r.key.startsWith('control.')).length;
    const red = results.filter((r) => !r.ok && !r.key.startsWith('control.')).length;
    console.log(`l2: ${green} serializer legs closed and surviving, ${red} red`);
    console.log(red || errors.length ? `MODULE: ${red || errors.length} FAILED` : 'MODULE OK');
    process.exitCode = red || errors.length ? 1 : 0;
  } finally {
    await browser.close();
    if (srv) { try { process.kill(-srv.pid, 'SIGTERM'); } catch (e) { try { srv.kill('SIGTERM'); } catch (e2) { /* gone */ } } }
  }
})().catch((e) => { console.error('PROBE CRASHED', e.stack || e.message); process.exit(2); });

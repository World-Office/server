// Gate probe for X3-WIRE: the shape serializer parts — insert.shape survives the docx
// round-trip (the X2-MEASURE defer-x3 register's one real docx gap: insert.shape ACTS —
// the ribbon's #insert-shape drives the engine's insert-shape op and the model carries the
// DocxShape — but the mutation dropped on the round-trip).
//
// THE LANE (l2-roundtrip.cjs's / backclose-roundtrip.cjs's house style — never a write into
// the page):
//   boot the LOCAL dist ?doc=rich-fixture.docx (#status ^(ready|engine) → woSetEditMode(true)
//   → the '.page canvas' click seeds focus; NO #tab-review; wide viewport — the ctx2 finding)
//   → the subject's OWN affordance: the INSERT tab's #insert-shape (each click inserts one
//   rect and selects it) → THE MODEL TRUTH QUOTED (dump_model's shapes[0]: kind, geometry,
//   anchored position, fill — the exact fields the round-trip must preserve) → THE SAVE:
//   import('/' + the dist .js) = the SAME cached trunk module index.html imports; the live
//   handle DISCOVERED by dump_model(h) === woProbe('model') scanning 1000..1200;
//   serialize_document(handle) = the exact wasm export Doc::to_docx that saveFileDocx runs
//   (a pure read) → the bytes land in dist/shape-gate.docx → THE REBOOT: page.goto(?doc=
//   shape-gate.docx) through the app's own parse lane → the reloaded model's shape tree
//   compared to the pre-save one.
//
// THE VERDICT: SURVIVE-OK shape when the affordance MUTATED the live model (the tree gains
// the shape) AND the reloaded model carries it with the SAME kind + geometry + anchored
// position + fill + wrap (dump_model equality on the shape fields). The `selected` flag is
// VIEW STATE — no OOXML markup carries a shape selection and Word reopens nothing selected
// (the census's chart-selected / X2-WIRE's shapes normalization) — excluded BY NAME, never
// silently. Fidelity bar: the MODEL carries kind+geometry; pixel/style parity is NOT this
// campaign's bar. Anything else is SURVIVE-FAIL with the pre-save → reloaded fields quoted.
// The lane controls print CONTROL-OK/CONTROL-FAIL (never counted): a session-drawn shape
// with NO save is dropped by a bare reload (persistence comes from the file); typed text
// through the save lane survives.
//
// RED on the base (X2-MEASURE, verdict lost): the writer re-emitted only shapes with a
// captured verbatim subtree and every session-drawn shape has none — the package carried no
// drawing at all. GREEN since X2-WIRE's generated-anchor writer (shape_drawing_xml →
// parse_block_shape), whose parts test module X3-WIRE extends with the round-trip proof.
// Exit code is the gate result.
//
// Usage: node gate/shape-roundtrip.cjs [baseUrl]   (no url: serves dist/ itself)
// Env:   SHAPE_PORT pins the static-serve port (default: a free one)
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
const SEED_TEXT = 'Shape roundtrip probe alpha bravo charlie delta.';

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

// ── the read: the shape tree's document content, dump_model equality on the shape fields ──
// `selected` is view state — excluded here BY NAME (the census's chart-selected precedent),
// never silently: what the round-trip must preserve is kind + geometry + position + fill.
const shapesTree = (m) => (m.shapes || []).map((s) => ({
  type: s.shape_type, w: s.width_emu, h: s.height_emu,
  float: s.float ? { a: s.float.align, x: s.float.offset_x, y: s.float.offset_y } : null,
  fill: s.fill === undefined ? null : s.fill,
  line: s.line === undefined ? null : s.line,
  wrap: s.wrap_mode === undefined ? null : s.wrap_mode,
}));
const text = (m) => (m.blocks || []).map((b) => ((b || {}).runs || []).map((r) => r.text || '').join('')).join('\n');

(async () => {
  // ── the local dist: served here on a PICKED port unless a base url was given ──
  let base = process.argv[2] || '';
  let srv = null;
  if (!base) {
    if (!fs.existsSync(path.join(DIST, 'index.html'))) { console.error('shape-gate: no dist/index.html — build first'); process.exit(2); }
    const fixtureName = path.basename(FIXTURE);
    fs.copyFileSync(FIXTURE, path.join(DIST, fixtureName));
    const port = parseInt(process.env.SHAPE_PORT || '0', 10) || await new Promise((res) => {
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
  if (!jsFile) { console.error('shape-gate: no trunk .js in dist/'); process.exit(2); }
  const bindingsUrl = '/' + jsFile;
  const FIX_URL = base + '?doc=' + path.basename(FIXTURE);
  console.log('shape-gate: serving ' + DIST + ' at ' + base + ' (bindings ' + bindingsUrl + ')');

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
    const insertShape = async () => {
      // The subject's own affordance: the INSERT tab's #insert-shape — the engine's insert
      // convention selects the shape it just drew (the one op target).
      await ensureTab('insert');
      const r = await clickId('insert-shape');
      await sleep(700);
      await ensureTab('layout');
      return r;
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
    const saveTo = async (name) => {
      const sb = await saveBytes();
      if (sb.error) throw new Error('save lane: ' + sb.error);
      const bytes = Buffer.from(sb.b64, 'base64');
      if (bytes.length !== sb.n || bytes.length < 100) throw new Error('save produced ' + sb.n + ' bytes');
      fs.writeFileSync(path.join(DIST, name), bytes);
      const docXml = zipEntry(bytes, 'word/document.xml');
      const docStr = docXml ? docXml.toString('utf8') : '';
      return { name, bytes, ms: sb.ms, handle: sb.handle,
        anchors: (docStr.match(/<wp:anchor /g) || []).length, carriesShape: docStr.includes('wps:wsp') };
    };

    // ── CONTROL 1: a session-drawn shape with NO save is dropped by a bare reload ──
    await boot(FIX_URL);
    await insertShape();
    const seeded = await model();
    await boot(FIX_URL);
    const bare = await model();
    const okC1 = shapesTree(seeded).length === 1 && shapesTree(bare).length === 0;
    console.log(`${okC1 ? 'CONTROL-OK' : 'CONTROL-FAIL'} control.pure-reload — 1 session-drawn shape, NO save, bare ?doc reload: ${okC1 ? 'dropped (persistence comes from the saved file)' : 'UNEXPECTED: seeded=' + shapesTree(seeded).length + ' bare=' + shapesTree(bare).length}`);
    results.push({ key: 'control.pure-reload', ok: okC1 });

    // ── CONTROL 2: typed text THROUGH the save lane survives ──
    await boot(FIX_URL);
    await seedText();
    const sv2 = await saveTo('shape-gate-control.seed.docx');
    await boot(base + '?doc=' + sv2.name);
    const after2 = await model();
    const okC2 = text(after2).includes(SEED_TEXT);
    console.log(`${okC2 ? 'CONTROL-OK' : 'CONTROL-FAIL'} control.seed-roundtrip — typed text → save → ?doc=<saved>: ${okC2 ? 'the seed survives (' + sv2.bytes.length + ' B)' : 'the lane itself lost the text'}`);
    results.push({ key: 'control.seed-roundtrip', ok: okC2 });

    // ── THE SUBJECT: insert.shape ──
    const acts = [];
    try {
      await boot(FIX_URL);
      const r = await insertShape();
      acts.push('click #insert-shape' + (r ? '' : ' (NOT clicked)'));
      const s1 = await settle();
      const mPost = await model();
      const tree = shapesTree(mPost);
      const mutated = tree.length === 1;
      // THE MODEL TRUTH QUOTED — the exact fields the round-trip must preserve.
      const truth = mutated ? JSON.stringify(tree[0]) : '(none)';
      const safe = 'shape';
      const saved = await saveTo('shape-gate.docx');
      await boot(base + '?doc=' + saved.name);
      const s2 = await settle();
      const mReload = await model();
      const reloaded = shapesTree(mReload);
      const carried = JSON.stringify(reloaded) === JSON.stringify(tree);
      const ok = mutated && carried && saved.carriesShape;
      const show = (v) => (v.length > 220 ? v.slice(0, 217) + '…' : v);
      console.log(`${ok ? 'SURVIVE-OK' : 'SURVIVE-FAIL'} shape — insert.shape — ${acts.join('; ')} — status '${s1}' — ${mutated ? 'the model gained the shape' : 'NOT MUTATED'} — model truth ${truth}` +
        ` — saved package ${saved.bytes.length} B, sha ${sha256(saved.bytes)}, ${saved.anchors} wp:anchor(s), ${saved.carriesShape ? 'carries the generated wps:wsp drawing' : 'DOES NOT CARRY the shape drawing'}, handle ${saved.handle}` +
        (ok ? ` — the reloaded model carries kind+geometry equal: ${show(JSON.stringify(reloaded[0]))}`
            : ` — pre-save ${show(mutated ? truth : '(none)')} → reloaded ${show(JSON.stringify(reloaded))}`) +
        `; reloaded status '${s2}'`);
      results.push({ key: 'insert.shape', ok, mutated, carried, carriesShape: saved.carriesShape, preSave: tree, reloaded, acts, saved: { name: saved.name, bytes: saved.bytes.length, sha256: sha256(saved.bytes), anchors: saved.anchors } });
    } catch (e) {
      console.log(`SURVIVE-FAIL shape — ${acts.join('; ')} — PROBE ERROR ${String(e && e.message ? e.message : e).slice(0, 200)}`);
      results.push({ key: 'insert.shape', ok: false, error: String(e && e.stack ? e.stack : e).slice(0, 600), acts });
    }

    if (errors.length) console.log('NOTE page errors: ' + errors.join(' | '));
    fs.writeFileSync(path.join(DIST, 'shape-roundtrip-results.json'), JSON.stringify({ at: new Date().toISOString(), via: 'gate/shape-roundtrip.cjs (local dist)', results }, null, 1));
    const green = results.filter((r2) => r2.ok && !r2.key.startsWith('control.')).length;
    const red = results.filter((r2) => !r2.ok && !r2.key.startsWith('control.')).length;
    console.log(`shape-gate: ${green} subject surviving with kind+geometry, ${red} red`);
    console.log(red || errors.length ? `MODULE: ${red || errors.length} FAILED` : 'MODULE OK');
    process.exitCode = red || errors.length ? 1 : 0;
  } finally {
    await browser.close();
    if (srv) { try { process.kill(-srv.pid, 'SIGTERM'); } catch (e) { try { srv.kill('SIGTERM'); } catch (e2) { /* gone */ } } }
  }
})().catch((e) => { console.error('PROBE CRASHED', e.stack || e.message); process.exit(2); });

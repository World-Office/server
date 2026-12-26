// Gate probe for X4-WIRE: complete the closable dialogs' field depth — the model slot
// decides. The MEASURE (wo-test-harness census/census/census-dialog2-acts.json) named each
// closable dialog's field gap; this gate proves the completed fields on the LOCAL dist
// (shape-roundtrip.cjs's lane — never a write into the page):
//
//   per completed dialog —
//     boot ?doc=rich-fixture.docx (#status ^(ready|engine) → woSetEditMode(true) → the
//     '.page canvas' click 120,220) → the dialog's OWN affordance (the ribbon button /
//     panel opener the census used) → set the NEW field → Apply/OK → the QUOTED model
//     effect (woProbe('model') before/after, the changed field printed verbatim)
//     → DEPTH-OK <dialog>   (a field with no model effect is a DEPTH-FAIL — never a pass)
//
//     for a field whose model slot PERSISTS (all six here) — THE ROUND TRIP:
//     save via the app's own serialize_document (the wasm export saveFileDocx runs; the
//     live handle DISCOVERED by dump_model(h) === woProbe('model') scanning 1000..1200)
//     → the bytes land in dist/dialog2-<dialog>.docx → reboot ?doc=<saved> through the
//     app's own parse lane → the field SURVIVES → SURVIVE-OK <dialog>.
//
//   CONTROL (never counted): typed text through the save/reboot lane survives — the lane
//   itself is proven before any dialog verdict rests on it. Zero page errors tolerated.
//
// Usage: node gate/dialog-depth2.cjs [baseUrl]   (no url: serves dist/ itself)
// Env:   DIALOG2_PORT pins the static-serve port (default: a free one)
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
const VIEWPORT = { width: 2400, height: 1400 }; // the census's width: the whole tab bar, panels stay clear

const paraText = (b) => ((b || {}).runs || []).map((r) => r.text || '').join('');
const findPara = (m, needle) => (m.blocks || []).find((b) => paraText(b).includes(needle));
const findTable = (m) => (m.blocks || []).find((b) => Array.isArray(b.rows));
// a stop's canonical shape (field-wise — the dump's serde key order must not matter)
const stopOf = (t) => t && { pos: t.pos, kind: t.kind, leader: t.leader === undefined ? null : t.leader };
const stopsOf = (m, needle) => {
  const p = findPara(m, needle);
  const st = p && (p.properties || {}).tab_stops;
  return Array.isArray(st) ? st.map(stopOf) : null;
};
const findComment = (m, author, text) => (m.comments || []).find((c) => c.author === author && c.text === text) || null;
const show = (v) => (v.length > 260 ? v.slice(0, 257) + '…' : v);

(async () => {
  let base = process.argv[2] || '';
  let srv = null;
  if (!base) {
    if (!fs.existsSync(path.join(DIST, 'index.html'))) { console.error('depth2: no dist/index.html — build first (trunk build --release)'); process.exit(2); }
    const fixtureName = path.basename(FIXTURE);
    fs.copyFileSync(FIXTURE, path.join(DIST, fixtureName));
    const port = parseInt(process.env.DIALOG2_PORT || '0', 10) || await new Promise((res) => {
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
  if (!jsFile) { console.error('depth2: no trunk .js in dist/'); process.exit(2); }
  const bindingsUrl = '/' + jsFile;
  const FIX_URL = base + '?doc=' + path.basename(FIXTURE);
  console.log('depth2: serving ' + DIST + ' at ' + base + ' (bindings ' + bindingsUrl + ')');

  const { chromium } = require('@playwright/test');
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: VIEWPORT });
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e).slice(0, 200)));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text().slice(0, 200)));
  const results = [];
  try {
    // ── reads ──
    const model = async () => JSON.parse(await page.evaluate(() => window.woProbe('model')));
    const status = () => page.evaluate(() => (document.getElementById('status') || {}).textContent || '');
    const settle = async () => {
      let s = await status();
      for (let i = 0; i < 10; i++) { await sleep(250); const s2 = await status(); if (s2 === s) return s; s = s2; }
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
    // ── DOM helpers (the census's: the first VISIBLE twin of an id wins) ──
    const esc = (id) => id.replace(/^#/, '').replace(/(:|\.|\[|\]|\/|#)/g, '\\$1');
    const visible = async (sel) => {
      const loc = page.locator(sel);
      const n = await loc.count();
      for (let i = 0; i < n; i++) {
        const el = loc.nth(i);
        if (await el.isVisible().catch(() => false)) return el;
      }
      return null;
    };
    const clickId = async (id) => {
      const el = await visible('#' + esc(id));
      if (!el) return false;
      await el.click({ timeout: 4000 });
      return true;
    };
    const fillId = async (id, v) => {
      const el = await visible('#' + esc(id));
      if (!el) return false;
      const tag = await el.evaluate((e) => e.tagName);
      if (!['INPUT', 'TEXTAREA'].includes(tag)) return false;
      await el.fill(String(v), { timeout: 4000 });
      return true;
    };
    const selectId = async (id, v) => {
      const el = await visible('#' + esc(id));
      if (!el) return false;
      await el.selectOption(String(v), { timeout: 4000 }); // fires BOTH input and change
      return true;
    };
    const checkId = async (id, on) => {
      const el = await visible('#' + esc(id));
      if (!el) return false;
      if (on) await el.check({ timeout: 4000 }); else await el.uncheck({ timeout: 4000 });
      return true;
    };
    const ensureTab = async (tab) => {
      if (!(await page.locator('#tab-' + tab).count())) return false;
      const cur = await page.evaluate(() => (document.querySelector('section[role=tabpanel]') || {}).getAttribute('data-tab') || '');
      if (cur !== tab) { await page.locator('#tab-' + tab).click(); await sleep(400); }
      return true;
    };
    const typeText = async (text) => {
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 220 } });
      await sleep(200);
      await page.keyboard.type(text, { delay: 3 });
      await sleep(400);
    };
    // the geometry seed (the margins/size dialogs refuse "the document has no page
    // geometry" on the fixture — its sectPr carries no explicit setup): the engine's OWN
    // export set_page_geometry_for_size on the LIVE handle (dump_model(h) === woProbe('model')).
    const discoverHandle = () => page.evaluate(async (url) => {
      const live = window.woProbe ? window.woProbe('model') : null;
      const m = await import(url);
      if (typeof m.dump_model !== 'function') return { error: 'bindings missing dump_model' };
      for (let h = 1000; h < 1200; h++) {
        try { if (m.dump_model(h) === live) return { handle: h }; } catch (e) { /* not a live handle */ }
      }
      return { error: 'no live handle matched woProbe("model")' };
    }, bindingsUrl);
    const seedGeometry = async () => {
      const hd = await discoverHandle();
      if (hd.error) throw new Error('geometry seed: ' + hd.error);
      await page.evaluate(async ({ url, h }) => {
        const m = await import(url);
        m.set_page_geometry_for_size(h, 'A4', 'portrait', 90);
      }, { url: bindingsUrl, h: hd.handle });
      await sleep(400);
      return hd.handle;
    };
    // ── THE SAVE (the app's own serialize_document; the live handle discovered) ──
    const saveBytes = () => page.evaluate(async (url) => {
      const live = window.woProbe ? window.woProbe('model') : null;
      const m = await import(url);
      if (typeof m.serialize_document !== 'function' || typeof m.dump_model !== 'function')
        return { error: 'bindings missing (exports ' + Object.keys(m).length + ')' };
      let handle = -1;
      for (let h = 1000; h < 1200; h++) {
        try { if (m.dump_model(h) === live) { handle = h; break; } } catch (e) { /* not a live handle */ }
      }
      if (handle < 0) return { error: 'no live handle matched woProbe("model")' };
      const bytes = m.serialize_document(handle);
      const b = new Uint8Array(bytes);
      let s = '';
      for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode.apply(null, b.subarray(i, i + 0x8000));
      return { b64: btoa(s), n: b.length, handle };
    }, bindingsUrl);
    const saveTo = async (name) => {
      const sb = await saveBytes();
      if (sb.error) throw new Error('save lane: ' + sb.error);
      const bytes = Buffer.from(sb.b64, 'base64');
      if (bytes.length !== sb.n || bytes.length < 100) throw new Error('save produced ' + sb.n + ' bytes');
      fs.writeFileSync(path.join(DIST, name), bytes);
      // the part reader over THIS buffer (the probe's minimal ZIP walk; stored AND deflated)
      const u16 = (o) => bytes.readUInt16LE(o), u32 = (o) => bytes.readUInt32LE(o);
      const read = (name2) => {
        let eocd = -1;
        for (let i = bytes.length - 22; i >= Math.max(0, bytes.length - 65557); i--)
          if (u32(i) === 0x06054b50) { eocd = i; break; }
        if (eocd < 0) return null;
        const count = u16(eocd + 10), cdOff = u32(eocd + 16);
        let p = cdOff;
        for (let i = 0; i < count; i++) {
          const method = u16(p + 10), csize = u32(p + 20), nlen = u16(p + 28), xlen = u16(p + 30), clen = u16(p + 32), loff = u32(p + 42);
          const n = bytes.toString('utf8', p + 46, p + 46 + nlen);
          if (n === name2) {
            const start = loff + 30 + u16(loff + 26) + u16(loff + 28);
            const raw = bytes.subarray(start, start + csize);
            if (method === 0) return raw.toString('utf8');
            if (method === 8) return inflateRawSync(raw).toString('utf8');
            return null;
          }
          p += 46 + nlen + xlen + clen;
        }
        return null;
      };
      return { name, bytes, handle: sb.handle, doc: read('word/document.xml') || '', header: read('word/header1.xml') || '', comments: read('word/comments.xml') || '', sha: createHash('sha256').update(bytes).digest('hex').slice(0, 16) };
    };

    // ── the six completed dialogs (the census's closable-now rows, their named gap) ─────
    const acts = [
      {
        key: 'margins',
        gap: 'no gutter field (vs OO margins dialog)',
        run: async () => {
          await boot(FIX_URL);
          const h = await seedGeometry();
          const m0 = await model();
          await ensureTab('layout');
          const opened = await clickId('page-margins-dialog');
          await sleep(600);
          if (!opened) throw new Error('#page-margins-dialog not clicked');
          const filled = await fillId('margins-gutter', '1.5');
          if (!filled) throw new Error('#margins-gutter not filled (the new field is missing)');
          await clickId('dialog-ok');
          await sleep(600);
          const st = await settle();
          const m1 = await model();
          const sect1 = String(m1.raw_sect_pr || '');
          const effect = 'w:gutter="850"';
          const ok = sect1.includes(effect) && !String(m0.raw_sect_pr || '').includes('w:gutter="850"');
          const detail = `seeded A4/90pt (handle ${h}) → #margins-gutter=1.5cm → #dialog-ok → status '${st.slice(0, 90)}' — model raw_sect_pr ${ok ? 'gained' : 'LACKED'} ${effect} (before: ${show(String(m0.raw_sect_pr || '∅').slice(0, 120))})`;
          return { ok, detail, effect };
        },
        survive: async (saved) => {
          const m = await model();
          const sect = String(m.raw_sect_pr || '');
          const ok = sect.includes('w:gutter="850"');
          const detail = `reloaded model raw_sect_pr ${ok ? 'carries' : 'LOST'} w:gutter="850" — saved doc ${saved.doc.includes('w:gutter="850"') ? 'carries' : 'LOST'} it in word/document.xml`;
          return { ok, detail };
        },
      },
      {
        key: 'page-size',
        gap: 'no paper-source field (vs OO page-size dialog)',
        run: async () => {
          await boot(FIX_URL);
          const h = await seedGeometry();
          const m0 = await model();
          await ensureTab('layout');
          const opened = await clickId('page-size-dialog');
          await sleep(600);
          if (!opened) throw new Error('#page-size-dialog not clicked');
          const picked = await selectId('size-paper-source', '3');
          if (!picked) throw new Error('#size-paper-source not set (the new field is missing)');
          await clickId('dialog-ok');
          await sleep(600);
          const st = await settle();
          const m1 = await model();
          const sect1 = String(m1.raw_sect_pr || '');
          const effect = '<w:paperSrc w:val="3"/>';
          const ok = sect1.includes(effect) && !String(m0.raw_sect_pr || '').includes('paperSrc');
          const detail = `seeded A4/90pt (handle ${h}) → #size-paper-source="3" (Middle tray) → #dialog-ok → status '${st.slice(0, 90)}' — model raw_sect_pr ${ok ? 'gained' : 'LACKED'} ${effect}`;
          return { ok, detail, effect };
        },
        survive: async (saved) => {
          const m = await model();
          const sect = String(m.raw_sect_pr || '');
          const ok = sect.includes('<w:paperSrc w:val="3"/>');
          const detail = `reloaded model raw_sect_pr ${ok ? 'carries' : 'LOST'} <w:paperSrc w:val="3"/>`;
          return { ok, detail };
        },
      },
      {
        key: 'paragraph-settings',
        gap: 'no Tabs page in the modal (vs OO paragraph advanced settings)',
        run: async () => {
          await boot(FIX_URL);
          const seed = 'Tabs depth probe alpha';
          await typeText(seed + ' beta');
          const m0 = await model();
          await ensureTab('home');
          const opened = await clickId('para-settings');
          await sleep(600);
          if (!opened) throw new Error('#para-settings not clicked');
          const tab = await clickId('dialog-paragraph-tab-2');
          await sleep(300);
          if (!tab) throw new Error('#dialog-paragraph-tab-2 not clicked (no Tabs page)');
          const pos = await fillId('para-tabs-pos', '2');
          await selectId('para-tabs-align', 'center');
          await selectId('para-tabs-leader', 'dot');
          await clickId('para-tabs-set');
          await sleep(300);
          await clickId('dialog-ok');
          await sleep(600);
          const st = await settle();
          if (!pos) throw new Error('#para-tabs-pos not filled (the Tabs page fields are missing)');
          const m1 = await model();
          const stops = stopsOf(m1, seed);
          const want = [{ pos: 1134, kind: 'center', leader: 'dot' }];
          const before = stopsOf(m0, seed) || [];
          const ok = JSON.stringify(stops || []) === JSON.stringify(want) && before.length === 0;
          const detail = `typed '${seed} beta' → #para-settings → Tabs tab → #para-tabs-pos=2cm #para-tabs-align=center #para-tabs-leader=dot → #para-tabs-set → #dialog-ok → status '${st.slice(0, 80)}' — the seed paragraph's properties.tab_stops ${ok ? 'now' : 'NOT'} ${JSON.stringify(stops || [])}`;
          return { ok, detail, effect: JSON.stringify(stops || []) };
        },
        survive: async (saved, seed) => {
          const stops = stopsOf(await model(), seed);
          const ok = JSON.stringify(stops || []) === JSON.stringify([{ pos: 1134, kind: 'center', leader: 'dot' }]);
          const detail = `reloaded seed paragraph's properties.tab_stops ${ok ? 'carries' : 'LOST'} ${JSON.stringify(stops || [])} — saved doc ${saved.doc.includes('<w:tabs>') ? 'carries' : 'LOST'} <w:tabs>`;
          return { ok, detail };
        },
      },
      {
        key: 'watermark',
        gap: 'no font/size/color fields on the watermark (vs OO watermark dialog)',
        run: async () => {
          await boot(FIX_URL);
          await typeText('Watermark depth probe charlie');
          const m0 = await model();
          await ensureTab('layout');
          const opened = await clickId('watermark');
          await sleep(600);
          if (!opened) throw new Error('#watermark not clicked');
          const txt = await fillId('headers-value', 'DRAFT PROBE X4');
          if (!txt) throw new Error('#headers-value not filled');
          const f = await fillId('watermark-font', 'Times New Roman');
          await fillId('watermark-size', '90');
          await fillId('watermark-color', '7F7F7F');
          if (!f) throw new Error('#watermark-font not filled (the look fields are missing)');
          await clickId('headers-apply');
          await sleep(600);
          const st = await settle();
          const m1 = await model();
          const run = (((m1.header || {}).blocks || [])[0] || {}).runs
            ? m1.header.blocks[0].runs[0] : null;
          const got = run ? { text: run.text, font: run.font, size: run.font_size, color: run.color } : null;
          const want = JSON.stringify({ text: 'DRAFT PROBE X4', font: 'Times New Roman', size: 180, color: '7F7F7F' });
          const ok = JSON.stringify(got) === want && !(m0.header || {}).blocks;
          const detail = `#watermark → #headers-value=DRAFT PROBE X4 + #watermark-font="Times New Roman" #watermark-size=90pt #watermark-color=7F7F7F → #headers-apply → status '${st.slice(0, 80)}' — model header.blocks[0].runs[0] ${ok ? 'now' : 'NOT'} ${JSON.stringify(got)}`;
          return { ok, detail, effect: JSON.stringify(got) };
        },
        survive: async (saved) => {
          const m = await model();
          const run = (((m.header || {}).blocks || [])[0] || {}).runs ? m.header.blocks[0].runs[0] : null;
          const got = run ? { text: run.text, font: run.font, size: run.font_size, color: run.color } : null;
          const ok = JSON.stringify(got) === JSON.stringify({ text: 'DRAFT PROBE X4', font: 'Times New Roman', size: 180, color: '7F7F7F' });
          const detail = `reloaded model header.blocks[0].runs[0] ${ok ? 'carries' : 'LOST'} ${JSON.stringify(got)} — saved package ${saved.header ? 'carries word/header1.xml' : 'LOST word/header1.xml'}`;
          return { ok, detail };
        },
      },
      {
        key: 'text-to-table',
        gap: 'no heading-rows checkbox (vs OO convert-text-to-table)',
        run: async () => {
          await boot(FIX_URL);
          await typeText('alpha; beta; gamma');
          await page.keyboard.press('Enter');
          await page.keyboard.type('delta; eps; zeta', { delay: 3 });
          await sleep(300);
          await page.keyboard.press('Control+a');
          await sleep(250);
          const m0 = await model();
          await ensureTab('insert');
          const opened = await clickId('convert-text-to-table');
          await sleep(600);
          if (!opened) throw new Error('#convert-text-to-table not clicked');
          await fillId('text-to-table-columns', '2');
          const checked = await checkId('text-to-table-heading', true);
          if (!checked) throw new Error('#text-to-table-heading not checked (the new field is missing)');
          await clickId('dialog-ok');
          await sleep(700);
          const st = await settle();
          const m1 = await model();
          const t = findTable(m1);
          const rows = t ? t.rows : [];
          const ok = rows.length >= 2 && rows[0].is_header === true
            && rows.slice(1).every((r) => r.is_header === false)
            && !(findTable(m0) || { rows: [] }).rows.length;
          const detail = `two ;-paragraphs, Ctrl+A → #convert-text-to-table → #text-to-table-columns=2 + #text-to-table-heading ✓ → #dialog-ok → status '${st.slice(0, 90)}' — model table ${rows.length} rows: rows[0].is_header ${rows.length ? rows[0].is_header : '∅'}, every later row non-header: ${rows.length > 1 ? String(rows.slice(1).every((r) => !r.is_header)) : '∅'} (OO's Heading rows = the FIRST row)`;
          return { ok, detail, effect: `rows[0].is_header=${rows.length ? rows[0].is_header : '∅'}, body rows false` };
        },
        survive: async (saved) => {
          const rows = (findTable(await model()) || { rows: [] }).rows;
          const ok = rows.length >= 2 && rows[0].is_header === true && rows.slice(1).every((r) => !r.is_header);
          const detail = `reloaded model table ${rows.length} rows: rows[0].is_header=${rows.length ? rows[0].is_header : '∅'} — saved doc ${saved.doc.includes('<w:tblHeader/>') ? 'carries' : 'LOST'} <w:tblHeader/>`;
          return { ok, detail };
        },
      },
      {
        key: 'comment',
        gap: 'no @-mention/author field on the comment (vs OO comment popover)',
        run: async () => {
          await boot(FIX_URL);
          const seed = 'Comment depth probe delta';
          await typeText(seed);
          await page.keyboard.press('Control+a');
          await sleep(250);
          const m0 = await model();
          await ensureTab('insert');
          const opened = await clickId('insert-comment');
          await sleep(600);
          if (!opened) throw new Error('#insert-comment not clicked');
          const a = await fillId('comment-author', 'Ada Lovelace');
          await fillId('comment-value', 'Check this paragraph');
          if (!a) throw new Error('#comment-author not filled (the new field is missing)');
          await clickId('comment-add');
          await sleep(700);
          const st = await settle();
          const m1 = await model();
          const c = findComment(m1, 'Ada Lovelace', 'Check this paragraph');
          const had = !!findComment(m0, 'Ada Lovelace', 'Check this paragraph');
          const ok = !!c && !had;
          const detail = `typed '${seed}', Ctrl+A → #insert-comment → #comment-author="Ada Lovelace" + #comment-value → #comment-add → status '${st.slice(0, 80)}' — model comments gain author ${c ? JSON.stringify(c.author) : '∅'}${c ? `, text ${JSON.stringify(c.text)}` : ''} (the fixture's own comment(s) untouched: ${((m0.comments || []).length)} before → ${((m1.comments || []).length)} after)`;
          return { ok, detail, effect: c ? `author=${JSON.stringify(c.author)}` : '∅' };
        },
        survive: async (saved) => {
          const c = findComment(await model(), 'Ada Lovelace', 'Check this paragraph');
          const ok = !!c;
          const detail = `reloaded model comments carry author ${c ? JSON.stringify(c.author) : '∅'} — saved package ${saved.comments.includes('w:author="Ada Lovelace"') ? 'carries' : 'LOST'} the author in word/comments.xml`;
          return { ok, detail };
        },
      },
    ];
    const SEEDS = { 'paragraph-settings': 'Tabs depth probe alpha' };

    // ── CONTROL: typed text through the save/reboot lane survives ────────────────────────
    await boot(FIX_URL);
    await typeText('Lane control echo foxtrot.');
    const ctlSaved = await saveTo('dialog2-control.docx');
    await boot(base + '?doc=' + ctlSaved.name);
    const ctlText = (await model()).blocks.map(paraText).join('\n');
    const okCtl = ctlText.includes('Lane control echo foxtrot.');
    console.log(`${okCtl ? 'CONTROL-OK' : 'CONTROL-FAIL'} control.lane — typed text → serialize_document → ?doc=<saved>: ${okCtl ? `survives (${ctlSaved.bytes.length} B, handle ${ctlSaved.handle})` : 'the lane itself lost it — every verdict below is void'}; reloaded text ${show(JSON.stringify(ctlText.slice(0, 120)))}`);
    results.push({ key: 'control.lane', ok: okCtl });

    // ── THE SIX DIALOGS ──────────────────────────────────────────────────────────────────
    for (const act of acts) {
      const rec = { key: act.key, gap: act.gap };
      console.log(`depth2: ${act.key} (${act.gap}) …`);
      try {
        const r = await act.run();
        rec.depth = r;
        console.log(`${r.ok ? 'DEPTH-OK' : 'DEPTH-FAIL'} ${act.key} — ${act.gap} — ${r.detail}`);
        if (!r.ok) { results.push(rec); continue; }
        const seed = SEEDS[act.key];
        const savedName = `dialog2-${act.key}.docx`;
        const saved = await saveTo(savedName);
        rec.saved = { name: savedName, bytes: saved.bytes.length, sha256: saved.sha };
        await boot(base + '?doc=' + savedName);
        await settle();
        const sv = await act.survive(saved, seed);
        rec.survive = sv;
        console.log(`${sv.ok ? 'SURVIVE-OK' : 'SURVIVE-FAIL'} ${act.key} — save (${saved.bytes.length} B, sha ${saved.sha}) → reboot ?doc=${savedName} → ${sv.detail}`);
      } catch (e) {
        rec.error = String(e && e.message ? e.message : e).slice(0, 300);
        console.log(`DEPTH-FAIL ${act.key} — PROBE ERROR ${rec.error}`);
      }
      results.push(rec);
    }

    if (errors.length) console.log('PAGE-ERRORS: ' + errors.join(' | '));
    fs.writeFileSync(path.join(DIST, 'dialog-depth2-results.json'), JSON.stringify({ via: 'gate/dialog-depth2.cjs (local dist)', results }, null, 1));
    const depth = results.filter((r) => r.depth && r.depth.ok).length;
    const survive = results.filter((r) => r.survive && r.survive.ok).length;
    const ctl = results.filter((r) => r.key === 'control.lane' && r.ok).length;
    console.log(`depth2: ${depth} dialogs depth-completed (floor 5), ${survive} round-trips green, control.lane ${ctl ? 'ok' : 'RED'}, page errors ${errors.length}`);
    const green = depth >= 5 && survive === depth && ctl === 1 && errors.length === 0;
    console.log(green ? 'MODULE OK' : 'MODULE: FAILED');
    process.exitCode = green ? 0 : 1;
  } finally {
    await browser.close();
    if (srv) { try { process.kill(-srv.pid, 'SIGTERM'); } catch (e) { try { srv.kill('SIGTERM'); } catch (e2) { /* gone */ } } }
  }
})().catch((e) => { console.error('PROBE CRASHED', e.stack || e.message); process.exit(2); });

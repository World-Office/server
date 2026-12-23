// Gate probe for X-BACKCLOSE-WIRE: the 17 X-PERSIST "lost" rows (census/census/
// census-persist-acts.json — ops that ACT but whose mutation dropped on the docx round-trip),
// each driven through ITS OWN control, saved through the app's own save lane, rebooted through
// the app's own ?doc= boot, and judged on the reloaded model.
//
// THE LANE (census-persist-acts.cjs's, chart3-proven — never a write into the page):
//   boot ?doc=rich-fixture.docx → seed (typed prose on the '.page canvas' click — #canvas does
//   NOT focus the editor; Ctrl+A for the comment rows) → the row's OWN affordance (the
//   Collaboration review panel, the Layout dialogs, the ctx menu through a real right-click,
//   the OO shortcut on the #ime-bridge keydown surface) → THE SAVE: import('/' + the dist .js)
//   = the SAME cached trunk module index.html imports; the live handle DISCOVERED by
//   dump_model(h) === woProbe('model') scanning 1000..1200; serialize_document(handle) = the
//   exact wasm export Doc::to_docx that saveFileDocx runs (a pure read) → the bytes land in
//   dist/<saved>.docx → THE REBOOT: page.goto(?doc=<saved>) through the app's own parse lane
//   → the subject's state read from the reloaded model and compared to the pre-save state.
//   (Never a bare `Buffer` inside the browser evaluate — a swallowed ReferenceError exhausts
//   the handle scan; the bytes leave the page as base64.)
//
// THE VERDICT per subject: ROUNDTRIP-OK when the control MUTATED the live model (the subject's
// state differs from the seed's) AND the reloaded model carries exactly that state. Anything
// else is ROUNDTRIP-FAIL with the pre-save → reloaded values quoted. The two lane controls
// print CONTROL-OK/CONTROL-FAIL (never counted): typed text with NO save is dropped by a bare
// reload (persistence comes from the file); typed text through the save lane survives.
//
// RED on the base build for every subject (the serializer's merge dropped the model-owned
// parts — comments, settings, header, footnotes — and the theme/TOC never read back); GREEN
// after X-BACKCLOSE-WIRE's fixes. Exit code is the gate result.
//
// Usage: node gate/backclose-roundtrip.cjs [baseUrl]   (no url: serves dist/ itself)
// Env:   XBC_PORT pins the static-serve port (default: a free one)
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
const SEED_TEXT = 'Backclose probe alpha bravo charlie delta. Echo foxtrot golf hotel india.';
const ONLY = (process.env.XBC_ONLY || '').split(',').map((s) => s.trim()).filter(Boolean);

// ── the saved package's part list (the probe's minimal ZIP reader — no new dependency) ─────
function zipNames(buf) {
  const u16 = (o) => buf.readUInt16LE(o), u32 = (o) => buf.readUInt32LE(o);
  let eocd = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65557); i--)
    if (u32(i) === 0x06054b50) { eocd = i; break; }
  if (eocd < 0) throw new Error('no EOCD — not a zip');
  const count = u16(eocd + 10), cdOff = u32(eocd + 16);
  const out = [];
  let p = cdOff;
  for (let i = 0; i < count; i++) {
    if (u32(p) !== 0x02014b50) break;
    const nlen = u16(p + 28), xlen = u16(p + 30), clen = u16(p + 32);
    out.push(buf.toString('utf8', p + 46, p + 46 + nlen));
    p += 46 + nlen + xlen + clen;
  }
  return out;
}
function zipEntry(buf, name) {
  const u16 = (o) => buf.readUInt16LE(o), u32 = (o) => buf.readUInt32LE(o);
  let eocd = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65557); i--)
    if (u32(i) === 0x06054b50) { eocd = i; break; }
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

// ── the subjects: X-PERSIST's lost rows, each with its own control and its state read ─────
// step DSL (the probe's): T tab · C click #id (first visible twin) · F fill #id · CHK set a
// checkbox · P press a key · ST click the visible match whose text includes… · CTX the context
// menu item through a real right-click at the caret · TY type · CV canvas click.
const T = (tab) => ({ tab });
const C = (id) => ({ click: id });
const F = (id, v) => ({ fill: [id, v] });
const CHK = (sel, on) => ({ check: [sel, on] });
const P = (k) => ({ press: k });
const ST = (sel, text) => ({ selText: [sel, text] });
const CTX = (cmd) => ({ ctx: cmd });
const CTXK = (cmd) => ({ ctx: cmd, keepSelection: true });
const runText = (hf) =>
  ((hf && hf.blocks) || []).map((b) => ((b || {}).runs || []).map((r) => r.text || '').join('')).join('\n');
const runFields = (hf) =>
  ((hf && hf.blocks) || []).flatMap((b) => (b && b.fields) || []).map((f) => ({ instruction: f.instruction, kind: f.kind, cached_result: f.cached_result === undefined ? null : f.cached_result }));
const comments = (m) => (m.comments || []).map((c) => ({ id: c.id, author: c.author, text: c.text, resolved: !!c.resolved }));
const settingsOf = (m) => {
  const s = m.settings || {};
  return { track_changes: s.track_changes === undefined ? null : s.track_changes, auto_hyphenation: s.auto_hyphenation === undefined ? null : s.auto_hyphenation, do_not_hyphenate_caps: s.do_not_hyphenate_caps === undefined ? null : s.do_not_hyphenate_caps };
};
const headerState = (m) => (m.header ? { text: runText(m.header), fields: runFields(m.header) } : null);
const tocState = (m) => {
  const p = (m.blocks || []).find((b) => b && (b.fields || []).some((f) => f.kind === 'Toc'));
  if (!p) return null;
  const f = p.fields.find((x) => x.kind === 'Toc');
  return { instruction: f.instruction, cached_result: f.cached_result === undefined ? null : f.cached_result };
};

const SUBJECTS = [
  // ── the comments family (4 rows): word/comments.xml + commentsExtended.xml ──
  { key: 'review.resolve', seed: 'none', steps: [T('collaboration'), C('resolve-comment')],
    read: (m) => comments(m), expect: 'comments[0] resolved (commentsExtended w15:done)', part: 'word/commentsExtended.xml' },
  { key: 'review.delete', seed: 'none', steps: [T('collaboration'), C('delete-comment')],
    read: (m) => comments(m), expect: 'comment 1 deleted — one comment left (Grace Hopper)' },
  { key: 'review.comment', seed: 'textsel', steps: [T('collaboration'), C('add-comment'), F('comment-value', 'Backclose probe comment'), C('comment-add')],
    read: (m) => comments(m), expect: 'the new comment on the typed text (3 comments)', part: 'word/comments.xml' },
  { key: 'ctx.add-comment', seed: 'textsel', steps: [CTXK('addComment'), F('comment-value', 'Backclose probe comment'), C('comment-add')],
    read: (m) => comments(m), expect: 'the ctx-menu comment on the typed text (3 comments)' },
  // ── the header family (3 rows): word/header1.xml + its relationship + content type ──
  { key: 'ctx.edit-header', seed: 'text', steps: [CTX('editHeader'), F('headers-value', 'Backclose header probe'), C('headers-apply')],
    read: headerState, expect: 'the header text', part: 'word/header1.xml' },
  { key: 'page.watermark', seed: 'none', steps: [T('layout'), C('watermark'), F('headers-value', 'DRAFT'), C('headers-apply')],
    read: headerState, expect: 'the watermark paragraph in the header', part: 'word/header1.xml' },
  { key: 'shortcut.insertpagenumber', seed: 'text', steps: [P('Control+Shift+p')],
    read: headerState, expect: 'the PAGE / NUMPAGES fields in the header', part: 'word/header1.xml' },
  // ── settings.xml (5 rows): the typed switches ride the verbatim raw_xml capture ──
  { key: 'page.none', seed: 'none', steps: [T('layout'), C('hyphenation-dialog'), CHK('#hyphen-auto', false), C('dialog-ok')],
    read: settingsOf, expect: 'auto_hyphenation false (w:val="0")' },
  { key: 'page.automatic', seed: 'none', steps: [T('layout'), C('hyphenation-dialog'), CHK('#hyphen-auto', true), C('dialog-ok')],
    read: settingsOf, expect: 'auto_hyphenation true' },
  { key: 'page.hyphenation-options', seed: 'none', steps: [T('layout'), C('hyphenation-dialog'), CHK('#hyphen-auto', true), CHK('#hyphen-caps', true), C('dialog-ok')],
    read: settingsOf, expect: 'auto_hyphenation true + do_not_hyphenate_caps false' },
  { key: 'statusbar.btn-doc-review', seed: 'none', steps: [T('home'), C('track-changes')],
    read: settingsOf, expect: 'track_changes true (w:trackRevisions)' },
  { key: 'review.display-mode', seed: 'none', steps: [T('collaboration'), C('display-mode'), ST('#ops-review.open button.rv-mode', 'Reviewing')],
    read: settingsOf, expect: 'track_changes true (Reviewing turns tracking on)' },
  // ── theme (1 row): word/theme/theme1.xml's clrScheme reads back ──
  { key: 'page.colors', seed: 'none', steps: [T('layout'), C('colors'), C('th-Blueprint')],
    read: (m) => (m.theme ? { name: m.theme.name, colors: m.theme.colors } : null), expect: 'the Blueprint scheme', part: 'word/theme/theme1.xml' },
  // ── footnotes (1 row): word/footnotes.xml rides ──
  { key: 'references.footnote', seed: 'text', steps: [T('references'), C('insert-footnote')],
    read: (m) => (typeof m.footnotes_raw === 'string' ? m.footnotes_raw : null), expect: 'the footnotes part', part: 'word/footnotes.xml' },
  // ── the TOC (2 rows): the cached result and the instruction read back ──
  { key: 'table.update-table', seed: 'none', steps: [T('references'), C('update-toc')],
    read: tocState, expect: 'the rebuilt cached result' },
  { key: 'table.table-of-contents', seed: 'none', steps: [T('references'), C('toc-dialog'), C('dialog-ok')],
    read: tocState, expect: 'the composed instruction + rebuilt cached result' },
];

(async () => {
  // ── the local dist: served here on a PICKED port unless a base url was given ──
  let base = process.argv[2] || '';
  let srv = null;
  if (!base) {
    if (!fs.existsSync(path.join(DIST, 'index.html'))) { console.error('backclose: no dist/index.html — build first'); process.exit(2); }
    const fixtureName = path.basename(FIXTURE);
    fs.copyFileSync(FIXTURE, path.join(DIST, fixtureName));
    const port = parseInt(process.env.XBC_PORT || '0', 10) || await new Promise((res) => {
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
  if (!jsFile) { console.error('backclose: no trunk .js in dist/'); process.exit(2); }
  const bindingsUrl = '/' + jsFile;
  const FIX_URL = base + '?doc=' + path.basename(FIXTURE);
  console.log('backclose: serving ' + DIST + ' at ' + base + ' (bindings ' + bindingsUrl + ')');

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
      await settle();
    };
    // ── DOM helpers (the probe's: the first VISIBLE twin of an id; a pointer gesture at the
    // first visible match's centre for the ribbon swatches that close their panel on dispatch) ──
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
    const clickSel = async (sel, text) => {
      const loc = page.locator(sel);
      const n = await loc.count();
      for (let i = 0; i < n; i++) {
        const el = loc.nth(i);
        if (!(await el.isVisible().catch(() => false))) continue;
        if (text && !(((await el.textContent().catch(() => '')) || '').includes(text))) continue;
        const box = await el.boundingBox().catch(() => null);
        if (!box) continue;
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
        return true;
      }
      return false;
    };
    const fillSel = async (sel, v) => {
      const loc = page.locator(sel.startsWith('#') ? sel : '#' + sel);
      const n = await loc.count();
      for (let i = 0; i < n; i++) {
        const el = loc.nth(i);
        if (!(await el.isVisible().catch(() => false))) continue;
        await el.fill(String(v), { timeout: 4000 });
        return true;
      }
      return false;
    };
    const ensureTab = async (tab) => {
      if (!(await page.locator('#tab-' + tab).count())) return false;
      const cur = await page.evaluate(() => (document.querySelector('section[role=tabpanel]') || {}).getAttribute('data-tab') || '');
      if (cur !== tab) { await page.locator('#tab-' + tab).click(); await sleep(400); }
      return true;
    };
    const menuOpen = () => page.evaluate(() => { const m = document.getElementById('ctx-menu'); return !!m && m.classList.contains('open') && m.getBoundingClientRect().width > 0; });
    const ctxClick = async (cmd, keepSelection) => {
      // the caret's canvas point: the typed seed's first line (ctx2's text point)
      const box = await page.locator('.page canvas').first().boundingBox();
      const X = Math.round(box.x + 150), Y = Math.round(box.y + 230);
      let opened = true;
      let openPath = 'real right-click';
      if (keepSelection) {
        // the selection-preserving opener (ctx2's): the real right-click's mousedown collapses
        // the Ctrl+A selection — a dispatched contextmenu event keeps it.
        await page.locator('.page canvas').first().evaluate((el, xy) => {
          el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: xy[0], clientY: xy[1], button: 2 }));
        }, [X, Y]);
        await sleep(400);
        opened = await menuOpen();
        openPath = 'contextmenu-event dispatch (selection-preserving)';
      } else {
        await page.mouse.click(X, Y, { button: 'right' });
        try { await page.waitForSelector('#ctx-menu.open', { timeout: 2500, state: 'visible' }); } catch (e) { opened = false; }
      }
      if (!opened) return { ok: false, opened: false, openPath };
      const loc = page.locator('#ctx-menu button.ctx-item[data-ctx="' + cmd + '"]');
      if (!(await loc.count()) || !(await loc.first().isVisible().catch(() => false))) return { ok: false, opened: true, openPath };
      try { await loc.first().click({ timeout: 4000 }); await sleep(600); return { ok: true, opened: true, openPath }; }
      catch (e) { return { ok: false, opened: true, openPath, err: String(e).slice(0, 120) }; }
    };
    const seedText = async () => {
      await page.locator('.page canvas').first().click({ position: { x: 120, y: 220 } });
      await sleep(250);
      await page.keyboard.type(SEED_TEXT, { delay: 3 });
      await sleep(500);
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
      return { name, bytes, ms: sb.ms, handle: sb.handle, seamIsRead: (await bitmap()) === pngBefore, parts: zipNames(bytes) };
    };

    const text = (m) => (m.blocks || []).map((b) => ((b || {}).runs || []).map((r) => r.text || '').join('')).join('\n');
    // ── CONTROL 1: typed text with NO save is dropped by a bare reload ──
    if (!ONLY.length) {
      await boot(FIX_URL);
      await seedText();
      const typed = await model();
      await boot(FIX_URL);
      const bare = await model();
      const ok = text(typed).includes(SEED_TEXT) && !text(bare).includes(SEED_TEXT);
      console.log(`${ok ? 'CONTROL-OK' : 'CONTROL-FAIL'} control.pure-reload — typed text, NO save, bare ?doc reload: ${ok ? 'dropped (persistence comes from the saved file)' : 'UNEXPECTED: typed=' + text(typed).includes(SEED_TEXT) + ' bare=' + text(bare).includes(SEED_TEXT)}`);
      results.push({ key: 'control.pure-reload', ok });
      // ── CONTROL 2: typed text THROUGH the save lane survives ──
      await boot(FIX_URL);
      await seedText();
      const before = await model();
      const sv = await saveTo('backclose-saved-control.seed.docx');
      await boot(base + '?doc=' + sv.name);
      const after = await model();
      const ok2 = text(after).includes(SEED_TEXT) && text(before).includes(SEED_TEXT);
      console.log(`${ok2 ? 'CONTROL-OK' : 'CONTROL-FAIL'} control.seed-roundtrip — typed text → save → ?doc=<saved>: ${ok2 ? 'the seed survives (' + sv.bytes.length + ' B, ' + sv.parts.length + ' parts, save ' + (sv.seamIsRead ? 'a pure read' : 'CHANGED THE CANVAS?!') + ')' : 'the lane itself lost the text'}`);
      results.push({ key: 'control.seed-roundtrip', ok: ok2 });
    }

    // ── the subjects ──
    for (const subject of SUBJECTS) {
      if (ONLY.length && !ONLY.includes(subject.key)) continue;
      const acts = [];
      try {
        await boot(FIX_URL);
        if (subject.seed === 'text' || subject.seed === 'textsel') await seedText();
        if (subject.seed === 'textsel') { await page.keyboard.press('Control+a'); await sleep(250); }
        const mSeed = await model();
        const s0 = await settle();
        for (const st of subject.steps) {
          if (st.tab) { await ensureTab(st.tab); acts.push('tab:' + st.tab); }
          else if (st.click) { const r = await clickId(st.click); acts.push('click #' + st.click + (r ? '' : ' (NOT clicked)')); if (r) await sleep(450); }
          else if (st.selText) { const r = await clickSel(st.selText[0], st.selText[1]); acts.push("click '" + st.selText[1] + "' in " + st.selText[0] + (r ? '' : ' (NOT clicked)')); if (r) await sleep(450); }
          else if (st.fill) { const r = await fillSel(st.fill[0], st.fill[1]); acts.push("type '" + String(st.fill[1]).slice(0, 24) + "' into #" + st.fill[0] + (r ? '' : ' (NO visible field)')); await sleep(200); }
          else if (st.check) { const r = await page.locator(st.check[0]).first().setChecked(st.check[1], { timeout: 3000 }).then(() => true).catch(() => false); acts.push((st.check[1] ? 'check ' : 'uncheck ') + st.check[0] + (r ? '' : ' (FAILED)')); await sleep(200); }
          else if (st.press) { await page.keyboard.press(st.press); acts.push('key ' + st.press); await sleep(450); }
          else if (st.ctx) { const r = await ctxClick(st.ctx, st.keepSelection); acts.push(r.ok ? 'ctx-menu [' + st.ctx + '] (' + r.openPath + ')' : 'ctx-menu [' + st.ctx + '] NOT dispatched'); if (r.ok) await settle(); }
        }
        const s1 = await settle();
        const mPost = await model();
        const vSeed = JSON.stringify(subject.read(mSeed));
        const vPost = JSON.stringify(subject.read(mPost));
        const mutated = vPost !== vSeed;
        const safe = subject.key.replace(/[^a-z0-9.-]/gi, '_');
        const saved = await saveTo('backclose-saved-' + safe + '.docx');
        await boot(base + '?doc=' + saved.name);
        const s2 = await settle();
        const mReload = await model();
        const vReload = JSON.stringify(subject.read(mReload));
        const carried = !subject.part || saved.parts.includes(subject.part);
        const ok = mutated && vReload === vPost && carried;
        const show = (v) => (v.length > 160 ? v.slice(0, 157) + '…' : v);
        console.log(`${ok ? 'ROUNDTRIP-OK' : 'ROUNDTRIP-FAIL'} ${subject.key} — ${acts.join('; ')} — status '${s1}' — ${mutated ? 'mutated' : 'NOT MUTATED (seed ' + vSeed.length + ' B → post ' + vPost.length + ' B)'}${subject.part ? '; saved package ' + (carried ? 'carries ' : 'DOES NOT CARRY ') + subject.part : ''}; ${saved.bytes.length} B, ${saved.parts.length} parts, handle ${saved.handle}, save ${saved.seamIsRead ? 'a pure read' : 'CHANGED THE CANVAS?!'}; reloaded status '${s2}'` +
          (ok ? ` — ${subject.expect}: ${show(vPost)}` : ` — pre-save ${show(vPost)} → reloaded ${show(vReload)}`));
        results.push({ key: subject.key, ok, mutated, carried, preSave: vPost, reloaded: vReload, acts, status: { pre: s0, post: s1, reloaded: s2 }, saved: { name: saved.name, bytes: saved.bytes.length, sha256: sha256(saved.bytes), parts: saved.parts } });
      } catch (e) {
        console.log(`ROUNDTRIP-FAIL ${subject.key} — ${acts.join('; ')} — PROBE ERROR ${String(e && e.message ? e.message : e).slice(0, 200)}`);
        results.push({ key: subject.key, ok: false, error: String(e && e.stack ? e.stack : e).slice(0, 600), acts });
      }
    }
    if (errors.length) console.log('NOTE page errors: ' + errors.join(' | '));
    fs.writeFileSync(path.join(DIST, 'backclose-roundtrip-results.json'), JSON.stringify({ at: new Date().toISOString(), via: 'gate/backclose-roundtrip.cjs (local dist)', results }, null, 1));
    const green = results.filter((r) => r.key !== 'control.pure-reload' && r.key !== 'control.seed-roundtrip' && r.ok).length;
    const red = results.filter((r) => r.key !== 'control.pure-reload' && r.key !== 'control.seed-roundtrip' && !r.ok).length;
    console.log(`backclose: ${green} subjects round-trip green, ${red} red`);
    console.log(red ? `MODULE: ${red} FAILED` : 'MODULE OK');
    process.exitCode = red ? 1 : 0;
  } finally {
    await browser.close();
    if (srv) { try { process.kill(-srv.pid, 'SIGTERM'); } catch (e) { try { srv.kill('SIGTERM'); } catch (e2) { /* gone */ } } }
  }
})().catch((e) => { console.error('PROBE CRASHED', e.stack || e.message); process.exit(2); });

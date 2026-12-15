#!/usr/bin/env node
// contract-runner.cjs — executes the word parity contracts from the generated
// manifest (word-parity-contracts.json). Runs every entry that carries a
// machine-checkable assertion; skips covered-cluster/unclassified with a
// reason. Writes contract-results.json and prints actionable FAIL lines:
//   FAIL <token> (<tab>/<class>): expected X, observed Y
// Exit 1 if any non-xfail contract fails.
//
// Usage: node contract-runner.cjs [--only tok1,tok2] [--results FILE]
'use strict';
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');

// GL2-2 (2026-11-20): the parity lane boots its own editor UI. _boot.cjs's
// default still names the retired vanilla bundle
// (apps/web/apps/documenteditor-wysiwyg — moved to
// legacy/wysiwyg-python-editor on 2026-11-16) and now throws, so stage the
// UI root here, in preference order:
//   1. $EDITOR_UI_DIR (explicit, wins untouched)
//   2. the React canvas editor build that /word/ ships today
//      (apps/web/apps/documenteditor-react/dist — see make-editor-ui.sh)
//   3. the retired vanilla bundle materialized from git history, so a fresh
//      clone can still run the legacy DOM-contract lane
function stageEditorUi() {
  const root = fs.mkdtempSync(require('os').tmpdir() + '/wo-parity-ui-');
  const link = (dir) => { fs.symlinkSync(dir, path.join(root, 'word')); return root; };
  const react = path.resolve(__dirname, '../../apps/web/apps/documenteditor-react/dist');
  if (fs.existsSync(path.join(react, 'index.html'))) {
    console.log(`parity UI: react canvas editor (${react})`);
    return link(react);
  }
  const rev = '8ff5874f4^'; // last main commit that carried the vanilla bundle
  const prefix = 'apps/web/apps/documenteditor-wysiwyg/';
  let files = [];
  try {
    files = execFileSync('git', ['-C', path.resolve(__dirname, '../..'), 'ls-tree', '-r', '--name-only', rev, prefix],
      { encoding: 'utf8' }).split('\n').filter(Boolean);
  } catch (err) { /* no git history (shallow clone) — fall through */ }
  if (files.length) {
    const out = path.join(root, 'word');
    for (const f of files) {
      const rel = f.slice(prefix.length);
      const dest = path.join(out, rel);
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.writeFileSync(dest, execFileSync('git', ['-C', path.resolve(__dirname, '../..'), 'show', `${rev}:${f}`]));
    }
    console.log(`parity UI: retired vanilla bundle from git history ${rev} (${files.length} files)`);
    return root;
  }
  throw new Error('parity UI: no editor bundle — build apps/web/apps/documenteditor-react (pnpm build) or set EDITOR_UI_DIR');
}
if (!process.env.EDITOR_UI_DIR) process.env.EDITOR_UI_DIR = stageEditorUi();
const { ensureServer, launchBrowser, openEditor } = require('./_boot.cjs');

const args = process.argv.slice(2);
const arg = (n, d) => { const i = args.indexOf(n); return i >= 0 ? args[i + 1] : d; };
const only = arg('--only', null);
const RESULTS = arg('--results', path.join(__dirname, 'contract-results.json'));
const MANIFEST = arg('--manifest', path.join(__dirname, 'word-parity-contracts.json'));

const manifest = JSON.parse(fs.readFileSync(MANIFEST, 'utf8'));
// Overrides carry the executable details (selector/pre/xfail); re-read them so
// the runner always reflects the latest overrides without a regen step.
const overrides = require('./overrides-loader.cjs').loadOverrides(__dirname).entries;

const RUNNABLE = new Set(['format', 'structure', 'dialog', 'op', 'view']);
// contractFor — the executable spec for one manifest row. Precedence:
//   1. the manifest entry's own `contract` block (GL2-2: a promoted row
//      carries its VERIFIED spec in word-parity-contracts.json, which also
//      supersedes a stale drop-in xfail — without this, a row whose
//      behaviour was ported would stay a "known-gap (not driven)" forever
//      because the drop-in files are owned by other agents)
//   2. the overrides drop-in / base (selector/pre/key/assertion/xfail)
function contractFor(e) {
  const base = overrides[e.token] || overrides[e.feature] || null;
  const spec = e.contract;
  if (!spec) return base;
  const merged = { ...(base || {}), ...spec };
  if (spec.xfail !== true) merged.xfail = false; // promoted => driven for real
  return merged;
}
let entries = manifest.entries.filter(e => {
  if (e.contract) return RUNNABLE.has(e.effektClass); // manifest-promoted row
  // same key precedence as generate-manifest: binding token, then feature id
  const ov = overrides[e.token] || overrides[e.feature];
  if (!ov) return false; // no override => no executable contract yet
  return RUNNABLE.has(e.effektClass);
});
if (only) { const set = new Set(only.split(',')); entries = entries.filter(e => set.has(e.token)); }
if (!entries.length) { console.error('no runnable contracts (add overrides with assertion)'); process.exit(1); }

const sleep = ms => new Promise(r => setTimeout(r, ms));

// fillDialogSet: shared dialog field filler for dialog-input/dialog-action.
// set = [{selector, value}] (input/textarea -> fill, select -> selectOption,
// checkbox -> check/uncheck) or {selector, pickFirstOption: true} (select
// option index 1 — for selects populated from /api/documents where the
// doc id is only known at runtime). Returns an error string or null.
async function fillDialogSet(page, list, label) {
  for (const s of (list || [])) {
    const loc = page.locator(s.selector).first();
    if (await loc.count() === 0) return `${label}: field missing ${s.selector}`;
    if (s.pickFirstOption) {
      try { await loc.selectOption({ index: 1 }); }
      catch (e) { return `${label}: pickFirstOption failed on ${s.selector} (${String(e.message || e).slice(0, 60)})`; }
      continue;
    }
    const info = await loc.evaluate(el => ({ tag: el.tagName.toLowerCase(), type: el.type || '', hidden: !!el.closest('.wo-ovf') }));
    // CHROME-G: collapsed (wo-ovf) selects are display:none — Playwright's
    // actionability wait would hang 30s. Drive them synthetically instead.
    if (info.tag === 'select') {
      if (info.hidden) {
        await page.evaluate(({ sel, val }) => {
          const el = document.querySelector(sel);
          el.value = val;
          el.dispatchEvent(new Event('change', { bubbles: true }));
        }, { sel: s.selector, val: String(s.value) });
      } else await loc.selectOption(String(s.value));
    }
    else if (info.type === 'checkbox') { s.value ? await loc.check() : await loc.uncheck(); }
    else await loc.fill(String(s.value));
  }
  return null;
}

// Materialized fixture files for file-input contracts (assertion.files):
// real bytes on disk so Playwright setInputFiles produces a genuine FileList
// (setting input.value on type=file is a no-op). GIF passes IMAGE_TYPES.
const FIXTURE_FILES = {
  '1x1.gif': Buffer.from('R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7', 'base64'),
};
function resolveFixtureFile(name) {
  const data = FIXTURE_FILES[name];
  if (!data) throw new Error(`dialog-action: unknown fixture file ${name}`);
  const p = path.join(require('os').tmpdir(), 'wo-parity-fixture-' + name);
  fs.writeFileSync(p, data);
  return p;
}

function placeCaret(page) {
  return page.evaluate(() => {
    // The Leptos word editor has no #editor (ADR-F1 retired the React canvas
    // editor that owned it): its key target is the hidden #ime-bridge
    // textarea the engine binds keydown on (editor.rs). Focus that instead —
    // a chord then reaches the same handler a caret in the document would.
    const bridge = document.querySelector('#ime-bridge');
    if (bridge) { bridge.focus(); return; }
    const ed = document.querySelector('#editor');
    if (!ed) throw new Error('no #ime-bridge and no #editor: the page is not an editor');
    // Canvas editor (documenteditor-react): the document lives in the WASM
    // engine, #editor holds <canvas> pages and no selectable text nodes —
    // focus the canvas surface so a key chord reaches the editor's own key
    // handler (that IS the caret context for a canvas editor).
    const canvas = ed.querySelector('canvas');
    const walker = document.createTreeWalker(ed, NodeFilter.SHOW_TEXT);
    let node;
    while ((node = walker.nextNode())) {
      const txt = node.textContent.trim();
      if (txt.length >= 2) {
        const sel = window.getSelection(); const r = document.createRange();
        r.setStart(node, 0); r.setEnd(node, Math.min(4, txt.length));
        sel.removeAllRanges(); sel.addRange(r);
        if (canvas) canvas.focus();
        return;
      }
    }
    if (canvas) { canvas.focus(); return; }
    throw new Error('no text node in #editor to place the caret');
  });
}

// chordFromProse — ledger shortcut rows describe the WO binding in PROSE
// ("Ctrl+P opens native print dialog (WO window.print)", "Ctrl+V default
// rich paste; Ctrl+K = hyperlink (OO collision)"), not as a control id.
// Parse the first chord out of that prose into a Playwright key descriptor
// so a shortcut contract without an explicit override `key` is still driven
// by the real chord. Returns null when the prose names no chord (those rows
// are honest "no WO binding" gaps).
function chordFromProse(prose) {
  if (typeof prose !== 'string') return null;
  const MOD = { Ctrl: 'Control', Cmd: 'Meta', Control: 'Control', Meta: 'Meta', Alt: 'Alt', Shift: 'Shift' };
  const KEY = /^(?:[A-Za-z]|[0-9]|F\d+|Arrow(?:Up|Down|Left|Right)|PageUp|PageDown|Tab|Enter|Escape|Space|Minus|Plus|Delete|Home|End)$/;
  const tokens = prose.match(/\b(?:Ctrl|Cmd|Control|Meta|Alt|Shift)(?:\+(?:Ctrl|Cmd|Control|Meta|Alt|Shift))*\+[A-Za-z0-9]+\b/g) || [];
  const token = tokens.find((t) => {
    const p = t.split('+');
    return KEY.test(p[p.length - 1]);
  });
  if (!token) return null;
  const parts = token.split('+');
  const key = parts.pop();
  const mods = [...new Set(parts.map((m) => MOD[m]))];
  const normKey = /^[a-z]$/.test(key) ? `Key${key.toUpperCase()}`
    : /^[A-Z]$/.test(key) ? `Key${key}`
    : /^[0-9]$/.test(key) ? `Digit${key}`
    : key;
  return [...mods, normKey].join('+');
}

async function poll(page, fn, ms = 3000, step = 150) {
  const t0 = Date.now();
  let last;
  while (Date.now() - t0 < ms) { last = await fn(); if (last && last.ok) return last; await sleep(step); }
  return last;
}

// Prerequisites -------------------------------------------------------------
async function openFileMenu(page) {
  const visible = await page.evaluate(() => {
    // react FileMenu has no #file-menu — its panel is .de-file-menu-panel
    const m = document.querySelector('#file-menu, .de-file-menu-panel');
    return !!m && getComputedStyle(m).display !== 'none' && !m.hidden;
  });
  // react entry is button[data-tab="file"] and TOGGLES — only click when closed
  if (!visible) await page.click('#btn-file, button[data-tab="file"]');
  await page.waitForTimeout(200);
}

// Effect observers per assertion kind ---------------------------------------
async function checkEffect(page, ov, assertion) {
  switch (assertion.kind) {
    case 'dialog-input': {
      // depth contract: the OUTER trigger (ov.selector) already opened the
      // dialog. Fill assertion.set = [{selector, value}] (input/textarea →
      // fill, select → selectOption, checkbox → check/uncheck), optionally
      // click assertion.click (apply button), then assert EITHER a
      // dom-mutation (assertion.expect = {selector, absent?}) OR that the
      // dialog closed (assertion.dialog).
      for (const s of (assertion.set || [])) {
        const err = await fillDialogSet(page, [s], 'dialog-input');
        if (err) return { ok: false, observed: err };
      }
      for (const c of (Array.isArray(assertion.click) ? assertion.click : (assertion.click ? [assertion.click] : []))) {
        const btn = page.locator(c).first();
        if (await btn.count() === 0) return { ok: false, observed: `dialog-input: button missing ${c}` };
        // CHROME-G: wo-ovf apply buttons are display:none — click
        // synthetically, the command handler is what the contract tests.
        const hid = await btn.evaluate((el) => !!el.closest('.wo-ovf')).catch(() => false);
        if (hid) await page.evaluate((sel) => document.querySelector(sel).click(), c);
        else {
          await btn.scrollIntoViewIfNeeded({ timeout: 3000 }).catch(() => {});
          await btn.click();
        }
        await sleep(300);
      }
      if (assertion.event) {
        // dispatch-only dialogs (e.g. #coedit-mode change -> wo:coedit-mode):
        // assert the event was collected instead of a DOM/dialog effect
        return poll(page, (ev) => page.evaluate((name) => ({
          ok: (window.__woEvents || []).includes(name),
          observed: (window.__woEvents || []).length ? `events: ${(window.__woEvents || []).join(',')}` : 'no wo:* events observed',
        }), assertion.event), undefined);
      }
      if (assertion.expect && assertion.expect.selector) {
        return poll(page, (sel) => page.evaluate((a) => {
          const el = document.querySelector(a.sel);
          const text = el ? (el.textContent || '') : '';
          const textOk = a.contains ? text.includes(a.contains) : true;
          const lacksOk = a.lacks ? !text.includes(a.lacks) : true;
          const ok = (a.want ? !el : !!el) && textOk && lacksOk;
          const observed = a.want ? (el ? `still present: ${a.sel}` : 'gone')
            : (!el ? `no ${a.sel}`
              : !textOk ? `${a.sel} found but lacks "${a.contains}"`
              : !lacksOk ? `${a.sel} found but still contains "${a.lacks}"`
              : 'found');
          return { ok, observed };
        }, { sel: assertion.expect.selector, want: assertion.expect.absent, contains: assertion.expect.contains, lacks: assertion.expect.lacks }), undefined);
      }
      const dlg = assertion.dialog || '.dialog-overlay';
      const stillOpen = await page.evaluate((sel) =>
        [...document.querySelectorAll(sel)].filter(d => getComputedStyle(d).display !== 'none' && !d.hidden).length, dlg);
      return { ok: !stillOpen, observed: stillOpen ? `dialog still open after ${assertion.click || 'set'}` : `dialog closed after ${assertion.click || 'set'}` };
    }
    case 'dialog-action': {
      // depth contract: the OUTER trigger (ov.selector) already opened the
      // dialog; here we click assertion.button and assert the dialog closed.
      // assertion.open is optional — when present we open the dialog here
      // instead (used when the contract has no natural opener trigger).
      if (assertion.open && !ov.selector) {
        await page.keyboard.press('Escape').catch(() => {});
        await sleep(100);
        if (assertion.open.backstage) {
          await openFileMenu(page);
          await page.evaluate((p) => { const b = document.querySelector(`[data-pane="${p}"]`); if (!b) throw new Error('backstage row missing: ' + p); b.click(); }, assertion.open.backstage);
          await page.click(`[data-pane="${assertion.open.backstage}"]`).catch(() => {});
        } else if (assertion.open.selector) {
          if (assertion.open.woTab) {
            const needsClick = await page.evaluate((t) => { const pg = document.querySelector(`.ribbon-page[data-tab="${t}"]`); return pg && getComputedStyle(pg).display === 'none'; }, assertion.open.woTab);
            if (needsClick) { await page.click(`#tab-${assertion.open.woTab}`); await sleep(150); }
          }
          await page.evaluate((sel) => { const el = document.querySelector(sel); if (!el) throw new Error('dialog-action: opener missing ' + sel); el.click(); }, assertion.open.selector);
          await sleep(300);
        }
      }
      // optional field fill before the button (compare/combine selects)
      {
        const err = await fillDialogSet(page, assertion.set, 'dialog-action');
        if (err) return { ok: false, observed: err };
      }
      for (const f of (assertion.files || [])) {
        // file-input contracts (ctx.replace-image): setInputFiles fires the
        // input's change handler (onImageFileChange reads the file async and
        // arms the action button) — the click below auto-waits for enabled
        const fl = page.locator(f.selector).first();
        if (await fl.count() === 0) return { ok: false, observed: `dialog-action: file input missing ${f.selector}` };
        await fl.setInputFiles(resolveFixtureFile(f.fixture || '1x1.gif'));
        await sleep(150);
      }
      const btn = page.locator(assertion.button);
      if (await btn.count() === 0) return { ok: false, observed: `dialog-action: button missing ${assertion.button}` };
      // CHROME-G collapse + backstage always-visible lists: the button can
      // sit in a hidden container after the trigger step (e.g. export pane
      // toggled closed). Click synthetically — the close/apply handler is
      // what the assertion observes.
      const hid = await btn.evaluate((el) => !!(el.closest('[hidden]') || el.closest('.wo-ovf'))).catch(() => false);
      if (hid) await page.evaluate((sel) => document.querySelector(sel).click(), assertion.button);
      else {
        await btn.scrollIntoViewIfNeeded({ timeout: 3000 }).catch(() => {});
        await btn.click();
      }
      await sleep(300);
      // most actions close the dialog; assert the targeted dialog is gone
      const dlg = assertion.dialog || '.dialog-overlay';
      const stillOpen = await page.evaluate((sel) => {
        const roots = [...document.querySelectorAll(sel)].filter(d => getComputedStyle(d).display !== 'none' && !d.hidden);
        return roots.length;
      }, dlg);
      return { ok: !stillOpen, observed: stillOpen ? `dialog still open after ${assertion.button}` : `dialog closed after ${assertion.button}` };
    }
    case 'computed-style': {
      // Select the word under the caret, then read computed style of its element.
      return poll(page, () => page.evaluate(({ prop, equals }) => {
        const sel = window.getSelection();
        if (!sel || sel.isCollapsed) return { ok: false, observed: 'no-selection' };
        let el = sel.anchorNode && (sel.anchorNode.nodeType === 1 ? sel.anchorNode : sel.anchorNode.parentElement);
        if (!el || !el.closest('#editor')) return { ok: false, observed: 'caret outside #editor' };
        const v = getComputedStyle(el.closest('b,i,u,span,p') || el)[prop];
        return { ok: v === equals, observed: `${prop}=${v}`, expected: `${prop}=${equals}` };
      }, { prop: assertion.prop, equals: assertion.equals }));
    }
    case 'dom-mutation': {
      return poll(page, (sel) => page.evaluate((a) => {
        const el = document.querySelector(a.sel);
        const want = a.want; // {absent:true} inverts: element must be GONE
        const ok = want ? !el : !!el;
        return { ok, observed: want ? (el ? `still present: ${a.sel}` : 'gone') : (el ? 'found' : `no ${a.sel}`) };
      }, { sel: assertion.selector, want: assertion.absent }), undefined);
    }
    case 'dialog-visible': {
      return poll(page, () => page.evaluate((sel) => {
        const els = [...document.querySelectorAll(sel)];
        const vis = els.find(d => getComputedStyle(d).display !== 'none' && !d.hidden && d.getBoundingClientRect().width > 0);
        return { ok: !!vis, observed: vis ? `dialog visible (${vis.id || vis.className.split(' ')[0]})` : `no visible dialog among ${els.length} × ${sel}` };
      }, assertion.dialogSelector || '.dialog-overlay'));
    }
    case 'text-mutation': {
      // the click inserted/changed text (plain text runs, dates, fields…)
      return poll(page, () => page.evaluate((a) => {
        const el = document.querySelector(a.selector || '#editor');
        if (!el) return { ok: false, observed: `no ${a.selector || '#editor'}` };
        const text = a.html ? (el.innerHTML || '') : (el.textContent || '');
        let ok;
        if (a.containsDate) {
          const d = new Date();
          const y = new Date(Date.now() - 864e5); // midnight race: the dialog
          // may have rendered the date a second before the check
          const iso = (dt) => `${dt.getFullYear()}-${String(dt.getMonth() + 1).padStart(2, '0')}-${String(dt.getDate()).padStart(2, '0')}`;
          ok = text.includes(iso(d)) || text.includes(iso(y));
          return { ok, observed: `text ${ok ? 'contains' : 'lacks'} today/yesterday (${iso(d)}/${iso(y)})` };
        }
        const base = a.contains ? text.includes(a.contains) : ((a.lacks || a.empty) ? true : text.trim().length > 0);
        ok = base && (a.lacks ? !text.includes(a.lacks) : true) && (a.empty ? text.trim() === '' : true);
        return { ok, observed: ok ? `text matches ${JSON.stringify(a.contains || '(nonempty)')}${a.lacks ? ` and lacks ${JSON.stringify(a.lacks)}` : ''}${a.empty ? ' and is empty' : ''}` : `text mismatch (contains=${a.contains}, lacks=${a.lacks}, empty=${a.empty})` };
      }, assertion));
    }
    case 'dom-style': {
      // canvas-editor surfaces toggle state on an ANCESTOR box (the React
      // FileMenu renders every panel and flips display:none on the panel's
      // own content box), so `closest` walks up to the box that carries the
      // visible state.
      return poll(page, () => page.evaluate((a) => {
        let el = document.querySelector(a.selector);
        if (el && a.closest) el = el.closest(a.closest);
        if (!el) return { ok: false, observed: `no ${a.selector}` };
        const v = getComputedStyle(el)[a.prop];
        return { ok: v === a.equals, observed: `${a.prop}=${v}`, expected: `${a.prop}=${a.equals}` };
      }, assertion));
    }
    case 'dom-attr': {
      // attribute state on the editor root — the canvas editor publishes the
      // applied paste-special option (data-wo-paste-option) and the active
      // document tab (data-wo-file-tab/-move) there, after a real engine
      // mutation (see CanvasEditor.markPasteOption / cycleFileTab).
      return poll(page, () => page.evaluate((a) => {
        const el = document.querySelector(a.selector);
        if (!el) return { ok: false, observed: `no ${a.selector}` };
        const want = a.attrs || { [a.attr]: a.equals };
        const got = {}; let ok = true;
        for (const k of Object.keys(want)) { got[k] = el.getAttribute(k); if (got[k] !== want[k]) ok = false; }
        return { ok, observed: ok ? `attrs ${JSON.stringify(got)}` : `attrs ${JSON.stringify(got)}`, expected: JSON.stringify(want) };
      }, assertion));
    }
    case 'op-emitted':
      return poll(page, (ev) => page.evaluate((name) => ({
        ok: (window.__woEvents || []).includes(name),
        observed: (window.__woEvents || []).length
          ? `events: ${(window.__woEvents || []).join(',')}`
          : 'no wo:* events observed',
      }), assertion.event || `wo:${assertion.selector || ''}`), undefined);
    case 'select-value':
      // form combobox option-picking (react canvas lane): a native <select>'s
      // arrow-key selection is DOM property state — ArrowUp/Down mutates
      // .value without touching innerHTML, so the option change is only
      // observable through the property
      return poll(page, (a) => page.evaluate((a) => {
        const el = document.querySelector(a.selector);
        if (!el) return { ok: false, observed: `no ${a.selector}` };
        const v = el.value;
        return { ok: v === a.equals, observed: `${a.selector}.value=${v}`, expected: `value=${a.equals}` };
      }, assertion));
    case 'selection-moved':
      // caret/selection contracts: the before-state was captured on the
      // window (see trigger); pass iff the selection CHANGED (offsets,
      // node, or collapsed-flag) OR the viewport scrolled (PageUp/Down
      // scroll without moving the caret). Native contentEditable behavior
      // counts — Home/End/arrows/Ctrl+WordMove need no editor.js handler.
      return poll(page, () => page.evaluate(() => {
        const s = window.getSelection();
        const now = [s.anchorOffset, s.focusOffset, (s.anchorNode && s.anchorNode.data) || (s.anchorNode && s.anchorNode.nodeName) || '', s.isCollapsed, Math.round(window.scrollY)];
        const was = window.__woSel0;
        const ok = !!was && (was[0] !== now[0] || was[1] !== now[1] || was[2] !== now[2] || was[3] !== now[3] || was[4] !== now[4]);
        return { ok, observed: `selection ${JSON.stringify(was)} -> ${JSON.stringify(now)}` };
      }), undefined, undefined);
    case 'focus-moved':
      // modal focus-nav contracts (Tab/Shift+Tab between dialog fields):
      // before-state captured alongside __woSel0 in the trigger; pass iff
      // the ACTIVE ELEMENT changed (selection may be untouched)
      return poll(page, () => page.evaluate(() => {
        const now = (document.activeElement && (document.activeElement.id || document.activeElement.tagName)) || '';
        const was = window.__woFocus0;
        return { ok: !!was && was !== now, observed: `focus ${was} -> ${now}` };
      }), undefined, undefined);
    case 'rev-bump':
      // canvas-editor engine mutation contracts: before-state captured
      // in the trigger via __woRev0; pass iff the [data-wo-rev] counter
      // bumped (WASM engine applied the op, e.g. Ctrl+B bold in canvas mode)
      return poll(page, () => page.evaluate(() => {
        const rev = document.querySelector('[data-wo-rev]')?.getAttribute('data-wo-rev') || '';
        const was = window.__woRev0;
        return { ok: !!was && was !== rev, observed: `rev ${was} -> ${rev}` };
      }), undefined, undefined);
    case 'clipboard': {
      // headless clipboard: _boot grants clipboard-read/write permissions;
      // row asserts the system-clipboard payload (ctx copy/copy-hyperlink)
      const txt = await page.evaluate(() => navigator.clipboard.readText().catch(() => ''));
      const ok = assertion.contains ? txt.includes(assertion.contains) : txt.trim().length > 0;
      return { ok, detail: `clipboard=${txt.slice(0, 40)}` };
    }
    case 'viewport-flag': {
      // read a class / attribute / computed-style prop on a root element
      // (body, main, #editor …) after the click — for toggles that change
      // document-level state instead of selection state (zoom, dark doc,
      // format marks…)
      return poll(page, () => page.evaluate((a) => {
        const el = document.querySelector(a.rootSelector || 'main');
        if (!el) return { ok: false, observed: `no root ${a.rootSelector || 'main'}` };
        let v;
        if (a.hasClass) v = el.classList.contains(a.hasClass);
        else if (a.attr) v = el.getAttribute(a.attr);
        else if (a.prop) v = getComputedStyle(el)[a.prop];
        else return { ok: false, observed: 'viewport-flag needs hasClass|attr|prop' };
        const expected = a.equals === undefined ? (a.prop ? a.equals : true) : a.equals;
        const ok = v === expected || String(v) === String(expected);
        return { ok, observed: `${a.hasClass ? 'class:' + a.hasClass : a.attr || a.prop}=${v}`, expected: `${a.equals === undefined ? true : a.equals}` };
      }, assertion));
    }
    default:
      return { ok: false, observed: `unknown assertion.kind ${assertion.kind}` };
  }
}

async function subFeatureAudit(page, ov, dialogSel) {
  const dRoot = await page.$(dialogSel);
  if (!dRoot) return { missing: ['(no dialog)'] };
  const missing = [];
  for (const sf of (ov.subFeatures || [])) {
    const found = await page.evaluate(({ rootSel, sfSel }) => {
      const roots = [...document.querySelectorAll(rootSel)].filter(d => getComputedStyle(d).display !== 'none' && !d.hidden);
      return roots.some(root => root.querySelector(sfSel));
    }, { rootSel: dialogSel, sfSel: sf.selector });
    if (!found) missing.push(`${sf.name} (${sf.selector})`);
  }
  return { missing };
}

// Main -----------------------------------------------------------------------
(async () => {
  const server = await ensureServer();
  // Kill an owned server on EVERY exit path. The kill at the end of main() is
  // skipped when a step throws (e.g. '#editor' never appears): the server then
  // outlives the runner, squats on its port and poisons later gates, because
  // _boot.cjs reuses whatever answers on WO_PORT.
  if (server.owned && server.child) {
    const child = server.child;
    process.on('exit', () => { try { child.kill('SIGKILL'); } catch {} });
    for (const sig of ['SIGINT', 'SIGHUP', 'SIGTERM']) process.on(sig, () => process.exit(130));
  }
  const browser = await launchBrowser();
  const { ctx, page } = await openEditor(browser, server.base);
  // Fresh-document guarantee: contracts that SAVE (save/save-as flows) or
  // the acts census can persist an edited demo.docx on the docserver —
  // later contracts then start from a mutated doc and h1/font fixtures
  // break. Reset demo.docx to the pristine asset before every run.
  try { fs.copyFileSync(path.join(HERE, '../../assets/demo.docx'),
    path.join(HERE, '../../data/docs/demo.docx')); } catch (e) {} // owned-server layout; warm servers re-parse on load
  const results = [];
  let fails = 0;

  // Editor-capability probe (GL2-2). The pre-react overrides were written
  // against the legacy parity DOM contract (#status, .dialog-overlay,
  // #ctx-menu, the 100+ data-cmd controls). /word/ serves the React canvas
  // editor since 2026-11-16, which does not implement that DOM: driving
  // those rows there yields hundreds of "control not found" FAILs that say
  // nothing about the editor. Such rows are instead recorded as RETARGET
  // known-gaps (an explicit port backlog), and only rows carrying a
  // react-port spec (manifest `contract`) are driven for real.
  const caps = await page.evaluate(() => ({
    status: !!document.querySelector('#status'),
    dialogOverlay: !!document.querySelector('.dialog-overlay'),
  }));
  const legacyDom = caps.status && caps.dialogOverlay;
  if (!legacyDom) {
    console.log('parity lane: react canvas editor detected (no #status/.dialog-overlay) — legacy-DOM rows are recorded as retarget gaps');
  }

  for (const e of entries) {
    const ov = contractFor(e) || {};
    const woTab = ov.woTab || e.woTab;
    const res = { token: e.token, feature: e.feature, tab: e.tab, cls: e.effektClass, xfail: !!ov.xfail };
    if (!legacyDom && !e.contract) {
      res.ok = false; res.retarget = true; res.xfail = true;
      res.observed = 'retarget: react canvas editor has no legacy parity DOM (#status/.dialog-overlay/data-cmd vocabulary) — row needs a react-port spec (manifest "contract") before it can be verified again';
      results.push(res); continue;
    }
    if (legacyDom && e.contract && e.contract.ui === 'react') {
      // a react-port spec driven against the legacy bundle would only FAIL:
      // its selectors/assertions name the canvas editor's surfaces
      res.ok = false; res.xfail = true;
      res.observed = 'react-editor contract: the served editor is the legacy vanilla bundle (contract.ui=react)';
      results.push(res); continue;
    }
    // xfail fast-path: known gaps are counted without driving the page —
    // at CI scale their hidden-control scroll waits dominate the runtime.
    // Set WO_RUN_XFAILS=1 to exercise them for real (vocabulary debugging).
    if (res.xfail && !process.env.WO_RUN_XFAILS) {
      res.ok = false; res.observed = 'known-gap (fast-path: not driven)';
      results.push(res); continue;
    }
    try {
      // fresh page per contract: contracts must be independent (no state
      // bleed from previous toggles/inserts)
      await page.goto(`${server.base}/word/`, { waitUntil: 'domcontentloaded', timeout: 30000 });
      await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 20000 }); // ADR-F1: #editor retired with the React editor
      await page.waitForTimeout(1200);
      // 0. persisted-state reset BEFORE any other pre: zoom contracts must
      // not inherit a wo-zoom an earlier contract left in localStorage (the
      // key survives the per-contract page.goto) — drop it and reload so the
      // editor boots at the default 100% zoom. This makes the row
      // order-independent on the input side: its assertion observes a real
      // 100% -> X transition instead of whatever the previous row left.
      if (ov.pre === 'zoom-reset') {
        await page.evaluate(() => { try { localStorage.removeItem('wo-zoom'); } catch (e) {} });
        await page.goto(`${server.base}/word/`, { waitUntil: 'domcontentloaded', timeout: 30000 });
        await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 20000 }); // ADR-F1: #editor retired with the React editor
        await sleep(1200);
      }
      // 1. prerequisites FIRST (a control inside a closed menu is invisible;
      // then presence + hit-test (elementFromPoint, not just DOM)
      const preMenu = ['file-menu','list','ctx-menu','ctx-menu-react','ctx-menu-in-list','ctx-menu-in-table','ctx-menu-in-colspan-cell','ctx-menu-on-image','ctx-menu-on-chart','ctx-menu-cells','link-at-caret','chart-selection','chart-selection-line','ctx-menu-misspelled','ctx-menu-misspelled-react','ctx-menu-trackchanges','ctx-menu-two-objects','ctx-menu-on-comment','ctx-menu-on-field','ctx-menu-on-cc','grouped-objects','hf-editing','ctx-menu-on-vertical','formatted-selection','tracked-ahead','tracked-behind','ctx-menu-in-two-lists','bookmark-at-caret','ctx-menu-on-equation','ctx-menu-on-image-in-cell','custom-margins','in-table','in-table-last','object-selection','resetchar-bold','page2-caret','equation-selection','form-fields','form-fields-last','form-combobox','form-combobox-last','form-multiline','in-list','in-nested-list','hf-doc','dirty-undo','dirty-type','dirty-indent','dirty-ctx','dirty-undo-ctx','ctx-menu-textdir','chart-menu','ink-pen','long-doc','find-dialog','hf-caret','hf-caret-fill'].includes(ov.pre) || /^(backstage|menu|fluent-menu):/.test(ov.pre || ''); // list/ctx-menu manage their own caret
      if (ov.pre === 'file-menu') await openFileMenu(page);
      else if (ov.pre === 'canvas-type') {
        // canvas editor: type real text and select it so a format chord has
        // something to mutate (the WASM doc lives off-DOM; placeCaret alone
        // leaves an empty selection that formats as a no-op)
        const canvas = await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          const c = ed && ed.querySelector('canvas');
          if (c) c.focus();
          return !!c;
        });
        if (!canvas) throw new Error('canvas-type pre: no canvas surface');
        await page.keyboard.type('Hello canvas paragraph text.');
        await sleep(120);
        await page.keyboard.press('Control+a');
        await sleep(120);
      }
      else if (ov.pre === 'list') {
        // 'list' — build a two-item ordered list with the caret in the second
        // item (contracts like multilevel-list nesting need real list state)
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<ol><li>alpha</li><li>beta</li></ol><p>after</p>';
          const beta = ed.querySelectorAll('li')[1];
          const range = document.createRange();
          range.setStart(beta.firstChild, 1);
          range.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
      }
      else if (ov.pre === 'ctx-menu-in-list') {
        // ctx rows whose handlers need list state (BulletsAndNumbering,
        // SetNumberingValue…): build the list, select a word inside it, then
        // right-click inside that selection to open the context menu
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<ol><li>alpha</li><li>beta</li></ol><p>after</p>';
          const beta = ed.querySelectorAll('li')[1];
          const range = document.createRange();
          range.selectNodeContents(beta);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-in-list pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-react') {
        // react canvas editor text context menu (TextContextMenu): the
        // editor renders <canvas> pages inside #editor; isTextTarget matches
        // #editor so a right-click on the page opens .wo-text-context-menu
        // with [data-row-id] rows that dispatch wo-command. Type text so
        // the caret/selection exists, then dispatch contextmenu on the
        // canvas (Playwright right-click on a bare canvas is reliable here).
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const c = ed.querySelector('canvas');
          if (!c) throw new Error('ctx-menu-react pre: no canvas surface');
          c.focus();
        });
        await page.keyboard.type('Hello canvas context menu text.');
        await sleep(120);
        // right-click the canvas center (Playwright's mouse.click at a fixed
        // viewport point can land off the page — the canvas locator is safe)
        const c = page.locator('#editor canvas').first();
        const box = await c.boundingBox();
        if (!box) throw new Error('ctx-menu-react pre: no canvas box');
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
        await page.waitForSelector('.wo-text-context-menu', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'in-table-last') {
        // AddNewRow: caret collapsed in the LAST cell of the LAST row —
        // OO appends a fresh row on Tab there
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<table><tr><td>alpha cell</td><td>beta cell</td></tr><tr><td>gamma</td><td>delta</td></tr></table><p>after</p>';
          const cell = ed.querySelectorAll('td')[3];
          const range = document.createRange();
          range.setStart(cell.firstChild, 2);
          range.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(120);
      }
      else if (ov.pre === 'object-selection') {
        // floating object selected via real click (sets lastObjectPick —
        // the CHROMIUM-SELECTION-FIX path the editor relies on)
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const obj = '<div class="object" data-kind="shape" id="fixture-obj" style="width:120px;height:80px">FIRST</div>';
          const obj2 = '<div class="object" data-kind="shape" id="fixture-obj2" style="width:120px;height:80px">SECOND</div>';
          ed.innerHTML = '<p>before</p>' + obj + obj2 + '<p>after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-obj', { timeout: 3000 });
        await page.locator('#fixture-obj').click({ timeout: 5000 });
        await sleep(200);
      }
      else if (ov.pre === 'page2-caret') {
        // page-start nav contracts: keep the paginated demo doc (its
        // .wo-page sheets are the nav target), caret collapsed at the
        // start of the LAST page so PageUp has somewhere to go
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const pages = ed.querySelectorAll('[class*="wo-page"]');
          if (!pages.length) throw new Error('no wo-page sheets');
          const nx = pages[pages.length - 1];
          const t = nx.querySelector('p, h1, h2, td') || nx;
          const range = document.createRange();
          range.setStart(t.firstChild || t, Math.min(2, (t.firstChild && t.firstChild.length) || 0));
          range.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(120);
      }
      else if (ov.pre === 'equation-selection') {
        // equation alignment contracts: a vector-object equation, selected
        // via real click (sets lastObjectPick)
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>before</p><img id="fixture-eq" class="inline-object vector-object" data-kind="equation" data-spec=\"{\"family\":\"linear\",\"text\":\"y=x\"}\" alt="__wo-equation__" style="width:200px;height:60px" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"><p>after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-eq', { timeout: 3000 });
        await page.locator('#fixture-eq').click({ timeout: 5000 });
        await sleep(200);
      }
      else if (ov.pre === 'form-fields') {
        // form-field focus cycle: two fields, focus in the first input
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>F1 <span class="form-field wo-form-field" contenteditable="false" data-form-field="text"><input type="text" id="ff-1" value="one" style="pointer-events:auto"></span> mid <span class="form-field wo-form-field" contenteditable="false" data-form-field="dropdown"><select id="ff-2" style="pointer-events:auto"><option value="a">Alpha</option><option value="b">Beta</option></select></span> F2</p>';
          const first = ed.querySelector('#ff-1');
          if (first) first.focus();
        });
        await sleep(150);
      }
      else if (ov.pre === 'form-fields-last') {
        // form-field focus nav UPWARD: focus starts on the SECOND control
        // so Shift+Tab has a previous form field to land on
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>F1 <span class="form-field wo-form-field" contenteditable="false" data-form-field="text"><input type="text" id="ff-1" value="one" style="pointer-events:auto"></span> mid <span class="form-field wo-form-field" contenteditable="false" data-form-field="dropdown"><select id="ff-2" style="pointer-events:auto"><option value="a">Alpha</option><option value="b">Beta</option></select></span> F2</p>';
          const last = ed.querySelector('#ff-2');
          if (last) last.focus();
        });
        await sleep(150);
      }
      else if (ov.pre === 'form-combobox') {
        // combobox option picking: focus inside the dropdown select
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>Combo <span class="form-field wo-form-field" contenteditable="false" data-form-field="dropdown"><select id="ff-cb" style="pointer-events:auto"><option value="a">Alpha</option><option value="b">Beta</option><option value="c">Gamma</option></select></span> end</p>';
          const cb = ed.querySelector('#ff-cb');
          if (cb) cb.focus();
        });
        await sleep(150);
      }
      else if (ov.pre === 'form-combobox-last') {
        // combobox option picking UPWARD: focus at the LAST option so
        // ArrowUp has an option to fall back to
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>Combo <span class="form-field wo-form-field" contenteditable="false" data-form-field="dropdown"><select id="ff-cb" style="pointer-events:auto"><option value="a">Alpha</option><option value="b">Beta</option><option value="c">Gamma</option></select></span> end</p>';
          const cb = ed.querySelector('#ff-cb');
          if (cb) { cb.selectedIndex = cb.options.length - 1; cb.focus(); }
        });
        await sleep(150);
      }
      else if (ov.pre === 'form-multiline') {
        // multiline form line break: caret inside the editable field
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>ML <span class="form-field wo-form-field" data-form-field="multiline" contenteditable="true" id="ff-ml">first line</span> end</p>';
          const ml = ed.querySelector('#ff-ml');
          if (!ml) throw new Error('multiline field missing');
          ed.focus();
          const r = document.createRange();
          r.setStart(ml.firstChild, ml.firstChild.length);
          r.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges(); sel.addRange(r);
        });
        await sleep(120);
      }
      else if (ov.pre === 'in-list') {
        // list indent: caret in a flat list item
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<ul><li id="li-mark">item one</li><li>item two</li></ul>';
          ed.focus();
          const li = ed.querySelector('#li-mark');
          const r = document.createRange();
          r.setStart(li.firstChild, 2);
          r.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges(); sel.addRange(r);
        });
        await sleep(120);
      }
      else if (ov.pre === 'in-nested-list') {
        // list outdent: caret in the nested (indented) item
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<ul><li>outer<ul><li id="li-nested">inner</li></ul></li></ul>';
          ed.focus();
          const li = ed.querySelector('#li-nested');
          const r = document.createRange();
          r.setStart(li.firstChild, 2);
          r.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges(); sel.addRange(r);
        });
        await sleep(120);
      }
      else if (ov.pre === 'hf-doc') {
        // header/footer navigation: keep the paginated demo doc, add both
        // page parts, caret at the start of the FIRST page body
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const pages = ed.querySelectorAll(':scope > [class*="wo-page"]');
          if (!pages.length) throw new Error('no wo-page sheets');
          const hdr = document.createElement('header');
          hdr.className = 'page-header';
          hdr.textContent = 'Head text';
          const ftr = document.createElement('footer');
          ftr.className = 'page-footer';
          ftr.textContent = 'Foot text';
          ed.insertBefore(hdr, ed.firstChild);
          ed.appendChild(ftr);
          const t = pages[0].querySelector('p, h1, h2, td') || pages[0];
          const range = document.createRange();
          range.setStart(t.firstChild || t, 2);
          range.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges(); sel.addRange(range);
          ed.focus();
        });
        await sleep(120);
      }
      else if (ov.pre === 'resetchar-bold') {
        // ResetChar fixture: text + bold selection, so Ctrl+Space has
        // direct formatting to strip
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>Willkommen bei World Office</p>';
          const p = ed.querySelector('p');
          const r = document.createRange();
          r.selectNodeContents(p);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(r);
          ed.focus();
        });
        await sleep(100);
        await page.evaluate(() => { document.execCommand('bold'); });
        await sleep(100);
        // keep the selection — the trigger fires on it
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          const p = ed.querySelector('p');
          if (!p) return;
          const r = document.createRange();
          const inner = p.querySelector('b') ? p.querySelector('b').firstChild : p.firstChild;
          r.selectNodeContents(inner ? inner.parentNode || inner : p);
          r.setEnd(p, p.childNodes.length);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(r);
          ed.focus();
        });
        await sleep(120);
      }
      else if (ov.pre === 'dirty-type') {
        // ctx Undo contracts: type text (no undo) so the undo click has
        // something to remove — observable is the typed marker vanishing
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.focus();
        });
        await page.keyboard.type(' zz');
        await sleep(80);
      }
      else if (ov.pre === 'dirty-undo') {
        // redo needs an UNDONE change in the stack: type, then undo — the
        // trigger key (Ctrl+Y/Ctrl+Shift+Z) should redo it back. Canvas
        // editor: focus the <canvas> (the keydown handler lives there).
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const c = ed.querySelector('canvas');
          if (c) c.focus(); else ed.focus();
        });
        await page.keyboard.type('zz ');
        await page.keyboard.press('Control+z'); // editor's own undo handler owns the stack
        await sleep(100);
      }
      else if (ov.pre === 'long-doc') {
        // scroll contracts need more than one viewport of content; scrollup
        // additionally starts at the BOTTOM so PageUp has somewhere to go
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const p = [];
          for (let i = 0; i < 80; i++) p.push('<p>filler paragraph ' + i + ' for scroll contracts</p>');
          ed.innerHTML = p.join('') + '<p id="scroll-tail">tail</p>';
          window.__woScrolledDown = (ov2 => ov2)(window.scrollTo ? (window.scrollTo(0, document.body.scrollHeight), true) : false);
          const sel = window.getSelection();
          const range = document.createRange();
          range.setStart(document.getElementById('scroll-tail').firstChild, 2);
          range.collapse(true);
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(120);
      }
      else if (ov.pre === 'find-dialog') {
        // modal focus-nav contracts: open the find dialog and focus its
        // first input (the runner's own ctrl+f contract proved this flow)
        await page.evaluate(() => {
          const btn = document.querySelector('[data-cmd="find"]') || document.querySelector('#btn-find');
          if (btn) btn.click();
        });
        await page.waitForSelector('#find-dialog:not([hidden])', { timeout: 3000 }).catch(() => {});
        await page.evaluate(() => {
          const inp = document.querySelector('#find-dialog input, #find-dialog button');
          if (inp) inp.focus();
        });
        await sleep(100);
      }
      else if (ov.pre === 'hf-caret') {
        // header/footer contentEditable caret (react canvas editor): the
        // canvas body has no DOM selection — the HF region is the editor's
        // only DOM text surface (tiptap). Insert ▸ Footer enters footer
        // editing, then collapse the caret at the START of its text so a
        // navigation chord (End) has a measurable before-state
        await page.evaluate(() => {
          const tab = document.querySelector('#tab-insert');
          if (!tab) throw new Error('hf-caret pre: insert tab missing');
          tab.click();
        });
        await sleep(150);
        await page.evaluate(() => {
          const btn = document.querySelector('#btn-edit-footer');
          if (!btn) throw new Error('hf-caret pre: #btn-edit-footer missing');
          btn.click();
        });
        await page.waitForSelector('[data-header-footer-region="footer"] [contenteditable="true"] p', { timeout: 3000 });
        await page.evaluate(() => {
          const reg = document.querySelector('[data-header-footer-region="footer"]');
          const ce = reg.querySelector('[contenteditable="true"]');
          ce.focus();
          const n = reg.querySelector('p').firstChild;
          const range = document.createRange();
          range.setStart(n, 1);
          range.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
        });
        await sleep(100);
      }
      else if (ov.pre === 'hf-caret-fill') {
        // movement/selection chords need text to traverse: the hf-caret
        // fixture (footer contentEditable = the canvas editor's only DOM
        // text surface) filled with two paragraphs through real key events
        // (tiptap owns the DOM — innerHTML would be reconciled away); caret
        // collapsed at offset 1 so Home/Left have somewhere to go and
        // End/Right/Down/word-moves have text to cross.
        await page.evaluate(() => {
          const tab = document.querySelector('#tab-insert');
          if (!tab) throw new Error('hf-caret-fill pre: insert tab missing');
          tab.click();
        });
        await sleep(150);
        await page.evaluate(() => {
          const btn = document.querySelector('#btn-edit-footer');
          if (!btn) throw new Error('hf-caret-fill pre: #btn-edit-footer missing');
          btn.click();
        });
        await page.waitForSelector('[data-header-footer-region="footer"] [contenteditable="true"]', { timeout: 3000 });
        await page.evaluate(() => {
          document.querySelector('[data-header-footer-region="footer"] [contenteditable="true"]').focus();
        });
        await page.keyboard.press('Control+a');
        await page.keyboard.type('alpha beta gamma delta');
        await page.keyboard.press('Enter');
        await page.keyboard.type('epsilon zeta eta theta');
        await sleep(150);
        await page.evaluate(() => {
          const ce = document.querySelector('[data-header-footer-region="footer"] [contenteditable="true"]');
          const n = ce.querySelector('p').firstChild;
          const range = document.createRange();
          range.setStart(n, 1);
          range.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ce.focus();
        });
        await sleep(100);
      }
      else if (ov.pre === 'ink-pen') {
        // ink-tool contracts need the ink canvas live: pen on first
        await page.evaluate(() => {
          const pen=document.querySelector('#btn-ink-pen');
          if (pen) pen.click(); else throw new Error('#btn-ink-pen missing');
        });
        await sleep(120);
      }
      else if (ov.pre === 'dirty-undo-ctx') {
        // ctx Redo: type an undoable marker, undo it, open ctx menu — the
        // Redo click should bring the marker back
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.focus();
        });
        await page.keyboard.type(' zz');
        await page.keyboard.press('Control+z');
        await sleep(120);
        const r = await page.evaluate(() => {
          const ed = document.querySelector('#editor'); const b = ed.getBoundingClientRect();
          return { x: b.left + 60, y: b.top + 60 };
        });
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 }).catch(() => {});
        await sleep(150);
      }
      else if (ov.pre === 'dirty-indent') {
        // outdent contracts: type a marker, indent the paragraph via the
        // real Ctrl+M handler, so the outdent trigger has something to remove
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.focus();
        });
        await page.keyboard.type(' zz');
        await page.keyboard.press('Control+m');
        await sleep(150);
      }
      else if (ov.pre === 'dirty-ctx') {
        // ctx Undo/Redo: type a marker, then right-click the editor to open
        // the native-commands area of the context menu
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.focus();
        });
        await page.keyboard.type(' zz');
        await sleep(80);
        const r = await page.evaluate(() => {
          const ed = document.querySelector('#editor'); const b = ed.getBoundingClientRect();
          return { x: b.left + 60, y: b.top + 60 };
        });
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 }).catch(() => {});
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-textdir') {
        // text-direction submenu: place caret (applyTextDirection needs a
        // selection inside #editor), open ctx menu, then the TextDirection
        // parent so its [data-subitem="text-dir"] children unhide
        await placeCaret(page);
        const r0 = await page.evaluate(() => {
          const ed = document.querySelector('#editor'); const b = ed.getBoundingClientRect();
          return { x: b.left + 60, y: b.top + 60 };
        });
        await page.mouse.click(r0.x, r0.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await page.evaluate(() => {
          const btn = document.querySelector('[data-ctx="TextDirection"]');
          if (btn) btn.click(); else throw new Error('TextDirection missing');
        });
        await page.waitForSelector('[data-ctx="TextDirRotateDown"]:not([hidden])', { timeout: 2000 });
        await sleep(150);
      }
      else if (ov.pre === 'in-table') {
        // shortcut contracts that need table context (Tab next-cell, addnewrow,
        // table-page nav…): 2x2 table, caret collapsed in cell 1 — no
        // hit-test dance, the trigger is a key chord
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<table><tr><td>alpha cell</td><td>beta cell</td></tr><tr><td>gamma</td><td>delta</td></tr></table><p>after</p>';
          const cell = ed.querySelectorAll('td')[0];
          const range = document.createRange();
          range.setStart(cell.firstChild, 2);
          range.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
      }
      else if (ov.pre === 'ctx-menu-in-table') {
        // ctx rows gated on data-showif="table" (merge/split cells, row/column
        // ops…): build a 2×2 table, select a word inside cell 1, right-click
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<table><tr><td>alpha cell</td><td>beta cell</td></tr><tr><td>gamma</td><td>delta</td></tr></table><p>after</p>';
          const cell = ed.querySelectorAll('td')[0];
          const range = document.createRange();
          range.selectNodeContents(cell.firstChild);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-in-table pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-in-colspan-cell') {
        // ctx rows gated on data-showif="table" whose handler additionally
        // needs a SPANNED cell at the caret (TableSplitCell): splitTableCell()
        // early-returns unless the caret cell has colSpan/rowSpan > 1, so
        // build a 3-column table whose row-1 cell spans 2 columns, select a
        // word inside that merged cell, right-click
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<table><tr><td colspan="2">alpha cell</td><td>beta cell</td></tr><tr><td>gamma</td><td>delta</td><td>epsilon</td></tr></table><p>after</p>';
          const cell = ed.querySelector('td[colspan]');
          if (!cell || !cell.firstChild) throw new Error('colspan fixture cell missing');
          const range = document.createRange();
          range.selectNodeContents(cell.firstChild);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-in-colspan-cell pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-on-image') {
        // object-gated ctx rows (wrap/crop/rotate/alt-text/save-as-picture…):
        // insert a plain image, then right-click ON it (any mousedown over
        // img/div.object sets lastObjectPick, so hasObjectSel holds)
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>before <img id="fixture-img" alt="fixture" style="width:120px;height:80px" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"> after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-img', { timeout: 3000 });
        const box = await page.locator('#fixture-img').boundingBox();
        if (!box) throw new Error('ctx-menu-on-image: no img box');
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-on-object') {
        // edit-object contracts: editSelectedObject() requires a div.object
        // placeholder (isEditableObject) — seed one, select + right-click it
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>before <span id="obj-anchor"></span> after</p>';
          const o = document.createElement('div');
          o.className = 'object';
          o.id = 'fixture-obj';
          o.setAttribute('data-kind', 'shape');
          o.style.cssText = 'width:90px;height:70px;background:#dde6f0;display:inline-block';
          document.querySelector('#obj-anchor').replaceWith(o);
          ed.focus();
        });
        await page.waitForSelector('#fixture-obj', { timeout: 3000 });
        const box = await page.locator('#fixture-obj').boundingBox();
        if (!box) throw new Error('ctx-menu-on-object: no box');
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'peer-doc') {
        // compare/combine selects are populated from /api/documents minus the
        // current doc — create a second document so the select has an option
        const created = await page.evaluate(async () => {
          const res = await fetch('/api/documents/new', { method: 'POST' });
          if (!res.ok) return null;
          const data = await res.json();
          return data.doc_id || null;
        });
        if (!created) throw new Error('peer-doc: could not create second document');
        await sleep(100);
      }
      else if (ov.pre === 'ctx-menu-on-chart') {
        // chart-gated ctx rows: same as on-image but the fixture is a chart
        // vector object (img.vector-object[data-kind=chart] with a spec)
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const spec = { type: 'bar', title: 'Fixture', rows: [['A', '1'], ['B', '2']], elements: {} };
          const img = '<img id="fixture-chart" class="vector-object" data-kind="chart" alt="chart" style="width:420px;height:240px" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" data-spec="' + JSON.stringify(spec).replace(/"/g, '&quot;').replace(/&(?!(amp|lt|gt|quot);)/g, '&amp;') + '">';
          ed.innerHTML = '<p>before ' + img + ' after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-chart', { timeout: 3000 });
        const box = await page.locator('#fixture-chart').boundingBox();
        if (!box) throw new Error('ctx-menu-on-chart: no chart box');
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'chart-menu') {
        // chart-element menu items: fixture chart + select (activates the
        // contextual chart-design page), then open 'Chart elements' menu
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const spec = { type: 'bar', title: 'Fixture', rows: [['A', '1'], ['B', '2']], elements: {} };
          const img = '<img id="fixture-chart" class="vector-object" data-kind="chart" alt="chart" style="width:420px;height:240px" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" data-spec="' + JSON.stringify(spec).replace(/"/g, '&quot;').replace(/&(?!(amp|lt|gt|quot);)/g, '&amp;') + '">';
          ed.innerHTML = '<p>before ' + img + ' after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-chart', { timeout: 3000 });
        await page.locator('#fixture-chart').click({ timeout: 5000 });
        await page.waitForSelector('#tab-chart-design:not([hidden])', { timeout: 3000 });
        await sleep(200);
        await page.evaluate(() => {
          const trig = document.querySelector('[data-i18n="Chart.Elements"]');
          if (trig) trig.click(); else throw new Error('Chart elements trigger missing');
        });
        await sleep(200);
      }
      else if (ov.pre === 'chart-selection') {
        // chart-design tab is CONTEXTUAL: it appears only after clicking a
        // chart vector object (handler sets lastChartPick, unhides + activates
        // the tab). Fixture chart, real left-click, tab becomes clickable.
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const spec = { type: 'bar', title: 'Fixture', rows: [['A', '1'], ['B', '2']], elements: {} };
          const img = '<img id="fixture-chart" class="vector-object" data-kind="chart" alt="chart" style="width:420px;height:240px" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" data-spec="' + JSON.stringify(spec).replace(/"/g, '&quot;').replace(/&(?!(amp|lt|gt|quot);)/g, '&amp;') + '">';
          ed.innerHTML = '<p>before ' + img + ' after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-chart', { timeout: 3000 });
        await page.locator('#fixture-chart').click({ timeout: 5000 });
        await page.waitForSelector('#tab-chart-design:not([hidden])', { timeout: 3000 });
        await sleep(200);
      }
      else if (ov.pre === 'ctx-menu-cells') {
        // multi-cell ctx rows (merge cells…): selectedCells() = cells
        // intersecting the selection range — select across row 1's two cells,
        // right-click between them
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<table><tr><td>alpha cell</td><td>beta cell</td></tr><tr><td>gamma</td><td>delta</td></tr></table><p>after</p>';
          const tds = ed.querySelectorAll('td');
          const range = document.createRange();
          range.setStart(tds[0].firstChild, 0);
          range.setEnd(tds[1].firstChild, tds[1].firstChild.textContent.length);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-cells pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'link-at-caret') {
        // link-gated ctx rows (EditLink/RemoveLink…): anchor at the caret
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>see <a id="fixture-link" href="https://example.com/">link text</a> here</p>';
          const a = ed.querySelector('#fixture-link');
          const range = document.createRange();
          range.selectNodeContents(a);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('link-at-caret pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-misspelled') {
        // misspell-gated ctx rows (Ignore/IgnoreAll/AddToDictionary…):
        // fixture a pre-marked misspelling and right-click ON it (the gate
        // is misspellAtSelection() || event target inside span.wo-misspelled)
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>before <span id="fixture-miss" class="wo-misspelled" data-word="wordd">wordd</span> after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-miss', { timeout: 3000 });
        const box = await page.locator('#fixture-miss').boundingBox();
        if (!box) throw new Error('ctx-menu-misspelled: no span box');
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-misspelled-react') {
        // GL2-1 (2026-11-20): react canvas editor — the spellcheck menu owns
        // words decorated .spellcheck-error[data-word]; right-click ON the
        // fixture span and wait for the react menu (.spellcheck-context-menu)
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>before <span id="fixture-miss" class="spellcheck-error" data-word="wordd">wordd</span> after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-miss', { timeout: 3000 });
        // the canvas editor's overlay div eats real right-clicks (hit-test
        // lands on the overlay, not the span) — dispatch contextmenu on the
        // span directly; the menu listens on document and reads event.target
        await page.evaluate(() => {
          const el = document.querySelector('#fixture-miss');
          el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 100, clientY: 100 }));
        });
        await page.waitForSelector('.spellcheck-context-menu', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-trackchanges') {
        // trackchange-gated ctx rows (Accept/Reject change…): enable track
        // changes via the real UI toggle, fixture a tracked insertion, and
        // right-click inside it
        await page.evaluate(() => {
          const btn = document.querySelector('#btn-track-changes');
          if (btn) btn.click(); // setTrackChanges(true) + opens the dialog
          const close = document.querySelector('#btn-trackchanges-close');
          if (close) close.click();
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p><ins id="fixture-track" class="track-insert">added words</ins> tail text</p>';
          const range = document.createRange();
          range.selectNodeContents(ed.querySelector('#fixture-track'));
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await page.waitForSelector('#fixture-track', { timeout: 3000 });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-trackchanges pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-two-objects') {
        // multi-object ctx rows (Distribute h/v…): two fixture images, real
        // click on the first, Shift+click on the second (mousedown handler
        // adds to selectedObjects), then right-click
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const px = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';
          ed.innerHTML = '<p><img id="fixture-obj-a" alt="a" style="width:100px;height:60px" src="' + px + '"> <img id="fixture-obj-b" alt="b" style="width:100px;height:60px" src="' + px + '"> tail</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-obj-a', { timeout: 3000 });
        // multi-select needs SHIFT on BOTH clicks — a plain click only sets
        // lastObjectPick (single-object path), not selectedObjects[]
        await page.keyboard.down('Shift');
        await page.locator('#fixture-obj-a').click({ timeout: 5000 });
        await page.locator('#fixture-obj-b').click({ timeout: 5000 });
        await page.keyboard.up('Shift');
        const box = await page.locator('#fixture-obj-b').boundingBox();
        if (!box) throw new Error('ctx-menu-two-objects: no img box');
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-on-comment') {
        // comment-gated ctx rows (Delete/Resolve comment…): fixture a
        // span.comment, select inside it, right-click
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>before <span id="fixture-comment" class="comment" data-comment-id="c1">annotated text</span> after</p>';
          const sp = ed.querySelector('#fixture-comment');
          const range = document.createRange();
          range.selectNodeContents(sp);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-on-comment pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-on-field') {
        // field-gated ctx rows (Update/Edit/ToggleFieldCodes/Clear field…):
        // fixture a page-number field, select inside it, right-click
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>before <span id="fixture-field" class="page-number" data-field="page">1</span> after</p>';
          const sp = ed.querySelector('#fixture-field');
          const range = document.createRange();
          range.selectNodeContents(sp);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-on-field pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-on-cc') {
        // content-control ctx rows (Settings/Remove…): fixture a
        // span.content-control, select inside it, right-click
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>before <span id="fixture-cc" class="content-control" data-cc="rich">controlled text</span> after</p>';
          const sp = ed.querySelector('#fixture-cc');
          const range = document.createRange();
          range.selectNodeContents(sp);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-on-cc pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-on-vertical') {
        // text-direction rows (Horizontal): fixture a vertical-rl block,
        // select inside it, right-click — applyTextDirection('horizontal')
        // then has something to revert
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p id="fixture-vp" class="wo-textdir-down" style="writing-mode: vertical-rl" data-textdir="down">vertical text here</p>';
          const p = ed.querySelector('#fixture-vp');
          const range = document.createRange();
          range.selectNodeContents(p);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-on-vertical pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'grouped-objects') {
        // grouped-object rows (Ungroup): two fixture images multi-selected
        // (SHIFT on both clicks), grouped via the real Layout > Group command
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const px = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';
          ed.innerHTML = '<p><img id="fixture-obj-a" alt="a" style="width:100px;height:60px" src="' + px + '"> <img id="fixture-obj-b" alt="b" style="width:100px;height:60px" src="' + px + '"> tail</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-obj-a', { timeout: 3000 });
        await page.keyboard.down('Shift');
        await page.locator('#fixture-obj-a').click({ timeout: 5000 });
        await page.locator('#fixture-obj-b').click({ timeout: 5000 });
        await page.keyboard.up('Shift');
        await page.evaluate(() => {
          const btn = document.querySelector('[data-cmd="objectOp"][data-value="group"]');
          if (!btn) throw new Error('grouped-objects pre: group button missing');
          btn.click();
        });
        await page.waitForSelector('#editor .object-group', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'hf-editing') {
        // header/footer contextual tab rows: fixture a page-header and
        // double-click it — the editor dblclick handler runs enterHFMode,
        // which reveals the hidden header-footer ribbon tab
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<header class="page-header" id="fixture-hf"><p>Header text</p></header><p>body text</p>';
        });
        await page.waitForSelector('#fixture-hf', { timeout: 3000 });
        await page.locator('#fixture-hf').dblclick({ timeout: 5000 });
        await page.waitForSelector('#tab-header-footer:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'formatted-selection') {
        // clear-format rows: seed a strong run and select it — removeFormat
        // unwraps the inline formatting carrier
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>plain <strong id="fixture-fmt">bold text</strong> plain</p>';
          const st = ed.querySelector('#fixture-fmt');
          const range = document.createRange();
          range.selectNodeContents(st);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
      }
      else if (ov.pre === 'tracked-ahead' || ov.pre === 'tracked-behind') {
        // review.next/previous: seed one tracked change (ins.track-insert);
        // 'ahead' collapses the caret BEFORE it (next's first target),
        // 'behind' collapses it AFTER (prev's last target)
        await page.evaluate((which) => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>aaa<ins class="track-insert" id="fixture-tc">bbb</ins>ccc</p>';
          const range = document.createRange();
          if (which === 'ahead') range.setStart(ed.firstChild.firstChild, 1);
          else range.setStart(ed.firstChild.lastChild, 3);
          range.collapse(true);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        }, ov.pre === 'tracked-ahead' ? 'ahead' : 'behind');
        await sleep(100);
      }
      else if (ov.pre === 'ctx-menu-in-two-lists') {
        // continue-numbering: the merge needs a PRECEDING <ol> sibling;
        // seed two adjacent lists, caret inside the second, right-click
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<ol id="ol-a"><li>first</li><li>second</li></ol><ol id="ol-b"><li>third</li></ol><p>tail</p>';
          const li = ed.querySelector('#ol-b li');
          const range = document.createRange();
          range.selectNodeContents(li);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          ed.focus();
        });
        await sleep(100);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu-in-two-lists pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'bookmark-at-caret') {
        // cross-reference: the dialog target select is repopulated from
        // span.bookmark[data-name] — seed one bookmark, no menu needed
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<p>see <span class="bookmark" data-name="bm1" id="fixture-bm">the marker</span> here</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-bm', { timeout: 3000 });
        await sleep(100);
      }
      else if (ov.pre === 'ctx-menu-on-equation') {
        // equation-settings: vectorObjectAtSelection() needs an
        // img.vector-object[data-kind=equation] at the selection
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const img = '<img id="fixture-eq" class="vector-object" data-kind="equation" alt="equation" style="width:90px;height:36px" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7">';
          ed.innerHTML = '<p>before ' + img + ' after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-eq', { timeout: 3000 });
        await page.locator('#fixture-eq').click({ timeout: 5000 });
        const r = await page.evaluate(() => {
          const rect = document.querySelector('#fixture-eq').getBoundingClientRect();
          return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
        });
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        // vectorObjectAtSelection() reads the DOM selection anchor — anchor
        // it on the equation img itself (re-set after the right-click, which
        // collapses text selections)
        await page.evaluate(() => {
          const img = document.querySelector('#fixture-eq');
          window.getSelection().setBaseAndExtent(img, 0, img, 0);
        });
        await sleep(150);
      }
      else if (ov.pre === 'ctx-menu-on-image-in-cell') {
        // resize-to-cell: resizeSelectedObjectToCell needs the object inside
        // a table cell (obj.closest('td'))
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          ed.innerHTML = '<table><tbody><tr><td>cell <img id="fixture-img" alt="fixture" style="width:120px;height:80px" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"></td></tr></tbody></table>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-img', { timeout: 3000 });
        await page.locator('#fixture-img').click({ timeout: 5000 });
        const r = await page.evaluate(() => {
          const rect = document.querySelector('#fixture-img').getBoundingClientRect();
          return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
        });
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'custom-margins') {
        // page.last-custom: readCustomMargins() reads localStorage
        // wo-last-custom-margins at click time — seed it, then open the
        // Layout margins dropdown (same flow as the menu: pre)
        await page.evaluate(() => {
          localStorage.setItem('wo-last-custom-margins', JSON.stringify({ top: 120, bottom: 120, left: 130, right: 130 }));
          document.querySelector('#tab-layout').click();
        });
        await page.evaluate((sel) => {
          const el = document.querySelector(sel);
          if (!el) throw new Error('custom-margins pre: margins trigger missing ' + sel);
          el.click();
        }, '[data-i18n="Layout.Margins"]');
        await page.waitForSelector('.ribbon-page .menu-list:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if (ov.pre === 'chart-selection-line') {
        // up/down bars are line-only (CHART_ELEMENT_SUPPORT): same chart
        // fixture as chart-selection but type 'line' so the gate opens
        await page.evaluate(() => {
          const ed = document.querySelector('#editor');
          if (!ed) throw new Error('#editor missing');
          const spec = { type: 'line', title: 'Fixture', rows: [['A', '1'], ['B', '2']], elements: {} };
          const img = '<img id="fixture-chart" class="vector-object" data-kind="chart" alt="chart" style="width:420px;height:240px" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" data-spec="' + JSON.stringify(spec).replace(/"/g, '&quot;').replace(/&(?!(amp|lt|gt|quot);)/g, '&amp;') + '">';
          ed.innerHTML = '<p>before ' + img + ' after</p>';
          ed.focus();
        });
        await page.waitForSelector('#fixture-chart', { timeout: 3000 });
        await page.locator('#fixture-chart').click({ timeout: 5000 });
        await page.waitForSelector('#tab-chart-design:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if ((ov.pre || '').startsWith('menu:')) {
        // ribbon dropdown menu: pre = 'menu:<trigger-selector>' — click the
        // caret-btn trigger, wait for its .menu-list to unhide. The contract
        // selector then targets a button[role=menuitem] inside that list.
        const trig = ov.pre.slice(5);
        await page.evaluate((sel) => {
          const el = document.querySelector(sel);
          if (!el) throw new Error('menu pre: trigger missing ' + sel);
          // menus live inside their ribbon page — activate it first or the
          // list would unhide inside a display:none ancestor (invisible)
          const pg = el.closest('.ribbon-page[data-tab]');
          if (pg && getComputedStyle(pg).display === 'none') {
            document.querySelector(`#tab-${pg.dataset.tab}`).click();
          }
          el.click();
        }, trig);
        await page.waitForSelector('.ribbon-page .menu-list:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      else if ((ov.pre || '').startsWith('fluent-menu:')) {
        // Fluent UI dropdown: pre = 'fluent-menu:<trigger-selector>' — click
        // the trigger so the Fluent Menu popover (body-portal [role=menu])
        // mounts, then the contract selector targets a portal menuitem. The
        // trigger lives in its ribbon page; activate the page first. Fluent
        // menus need a real-ish mouse click (synthetic .click() on the
        // trigger leaves the popover closed in some builds) — use the real
        // mouse at the trigger center.
        const trig = ov.pre.slice('fluent-menu:'.length);
        // the insert-tab ribbon page is lazy-mounted: activate the tab first
        // so the trigger button exists, then click it to open the Fluent popover
        if (ov.woTab) await page.evaluate((t) => {
          const tb = document.querySelector(`#tab-${t}`);
          if (tb) tb.click();
        }, ov.woTab).catch(() => {});
        await sleep(300);
        await page.waitForSelector(trig, { timeout: 10000 }).catch(() => {});
        await page.evaluate((sel) => {
          const el = document.querySelector(sel);
          if (!el) throw new Error('fluent-menu pre: trigger missing ' + sel);
          el.scrollIntoView({ block: 'nearest' });
        }, trig);
        await sleep(200);
        const tb = await page.locator(trig).first().boundingBox();
        if (!tb) throw new Error('fluent-menu pre: no bounding box ' + trig);
        await page.mouse.click(tb.x + tb.width / 2, tb.y + tb.height / 2);
        await page.waitForSelector('[role="menuitem"]', { timeout: 3000 });
        await sleep(250);
      }
      else if ((ov.pre || '').startsWith('backstage:')) {
        // 'backstage:<pane>' — open the File backstage, then switch it to
        // <pane> (rows like [data-pane=info] swap the backstage panel;
        // controls inside the pane are invisible until then)
        await openFileMenu(page);
        await page.evaluate((p) => {
          const b = document.querySelector(`[data-pane="${p}"]`);
          if (!b) throw new Error('backstage row missing: ' + p);
          b.click();
        }, ov.pre.slice('backstage:'.length));
        await sleep(250);
      }
      else if (ov.pre === 'ctx-menu') {
        // open the context menu over the selected word (right-click inside
        // the selection preserves it, so ctx format/op handlers still see it;
        // data-showif-gated items stay hidden unless their state holds)
        await placeCaret(page);
        const r = await page.evaluate(() => {
          const s = window.getSelection();
          const rect = s && s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
          return rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
        });
        if (!r) throw new Error('ctx-menu pre: no selection rect');
        await page.mouse.click(r.x, r.y, { button: 'right' });
        await page.waitForSelector('#ctx-menu:not([hidden])', { timeout: 3000 });
        await sleep(150);
      }
      // 1b. ribbon tab context AFTER the pre (contextual tabs like
      // chart-design only become visible once the pre selected the object;
      // backstage/file-menu pres cover the ribbon, but those rows use
      // surface:/_ tab keys and never reach this click)
      if (woTab && !/^(surface:|_)/.test(woTab) && woTab !== 'backstage') {
        // a ctx-menu pre can leave the popup overlapping the ribbon — close it
        const menuOpen = await page.evaluate(() => { const m = document.querySelector('#ctx-menu'); return m && !m.hidden; });
        if (menuOpen) await page.keyboard.press('Escape');
        const needsClick = await page.evaluate((sel) => {
          const pg = document.querySelector(`.ribbon-page[data-tab="${sel}"]`);
          // react ribbon renders pages lazily: missing page also needs the tab click
          return !pg || getComputedStyle(pg).display === 'none';
        }, woTab);
        if (needsClick) { await page.click(`#tab-${woTab}`); await sleep(150); }
      }
      // data-cmd="[object Object]": e.wo is the {match,where} ledger join object whose wo.match is PROSE for shortcut rows — never interpolate it into a click selector; prose rows resolve to a KEY CHORD instead (chordFromProse).
      const woToken = e.wo && typeof e.wo.match === 'string' && !e.wo.match.includes(' ') ? e.wo.match : null;
      const key = ov.key || chordFromProse(e.wo && e.wo.match);
      const selector = ov.selector || (woToken ? `[data-cmd="${woToken}"]` : null);
      if (!key && !selector) throw new Error(`no trigger: neither a control selector nor a chord (wo.match=${JSON.stringify(e.wo && e.wo.match)})`);
      let portaled = false;
      if (!key) {
      portaled = typeof selector === 'string' && selector.startsWith('fluent-item:');
      if (portaled) {
        // Fluent portal menuitem by text — the popover body-portal items carry
        // no stable ids/classes; resolve the text label to the item.
        const label = selector.slice('fluent-item:'.length);
        await page.waitForSelector('[role="menuitem"]', { timeout: 3000 });
        const box = await page.evaluate((txt) => {
          const items = [...document.querySelectorAll('[role="menuitem"]')];
          const el = items.find((i) => (i.textContent || '').trim().includes(txt));
          if (!el) return null;
          const r = el.getBoundingClientRect();
          return { x: r.x + r.width / 2, y: r.y + r.height / 2, text: (el.textContent || '').trim().slice(0, 40) };
        }, label);
        if (!box) throw new Error('fluent item not found: ' + label);
        await page.mouse.click(box.x, box.y);
      }
      else {
      const loc = page.locator(selector).first();
      if (await loc.count() === 0) throw new Error(`control not found: ${selector}`);
      // hidden/unstable controls (contextual ctx items) never scroll into
      // view — the playwright default here is 30s, which xfail rows would
      // burn wholesale; 3s is plenty for genuinely visible controls
      await loc.scrollIntoViewIfNeeded({ timeout: 3000 }).catch(() => {});
      // The ribbon scrolls via transform on the active .ribbon-page, NOT
      // native overflow — scrollIntoViewIfNeeded is a no-op for ribbon
      // buttons pushed past the viewport edge. Drive the same transform
      // the ‹ › chevrons use, but only when the control is really offscreen.
      {
        const eh = await loc.elementHandle().catch(() => null);
        if (eh) {
          await page.evaluate((el) => {
            const pg = el.closest('.ribbon-page');
            if (!pg) return;
            const vw = document.documentElement.clientWidth;
            const r = el.getBoundingClientRect();
            if (r.left >= 0 && r.right <= vw) return; // already on screen
            const cur = new DOMMatrixReadOnly(getComputedStyle(pg).transform === 'none' ? '' : getComputedStyle(pg).transform).m41;
            const max = Math.max(0, pg.scrollWidth - pg.clientWidth);
            const target = Math.min(Math.max(0, r.left - cur - 60), max);
            pg.style.transform = target > 0 ? `translateX(${-target}px)` : '';
          }, eh).catch(() => {});
          await sleep(80);
        }
      }
      const box = await loc.boundingBox();
      const hit = box && await page.evaluate(({ x, y }) => {
        const el = document.elementFromPoint(x, y);
        return el && !!el.closest('button, [role=button], input, select, label');
      }, { x: box.x + box.width / 2, y: box.y + box.height / 2 });
      if (!hit) {
        // CHROME-G collapse doctrine (wo-ovf = hidden-but-wired): the
        // control is display:none by design (OO@1920 overflow parity) —
        // elementFromPoint can never hit it. Skip the hit-test for flagged
        // controls; the effect assertion below still proves the wiring,
        // and data-menu-target mirrors keep them user-reachable.
        const collapsed = await page.evaluate((sel) => {
          const el = document.querySelector(sel);
          return !!(el && el.closest('.wo-ovf'));
        }, selector).catch(() => false);
        if (!collapsed) throw new Error('control present but hit-test BLOCKED (elementFromPoint misses a control)');
      }
      } // end selector presence + hit-test (skipped for key-trigger contracts)
      } // end else (non-portaled selector)

      // 3. caret placement (not needed for menu/dialog flows)
      if (!preMenu) {
        // place the caret over the first word that actually has text
        await placeCaret(page);
      }

      // 3b. event collector for op-emitted assertions: a fresh window-level
      // wo:* CustomEvent listener per contract (arrow prefix keeps earlier
      // contracts' events out)
      if ((ov.assertion || {}).kind === 'op-emitted' || (ov.assertion || {}).event) {
        await page.evaluate(() => {
          window.__woEvents = [];
          window.__woCollect = (ev) => { if (window.__woEvents) window.__woEvents.push(ev.type); };
          window.addEventListener('wo:follow-move', window.__woCollect);
          window.addEventListener('wo:chart-3d', window.__woCollect);
          window.addEventListener('wo:chart-settings', window.__woCollect);
          window.addEventListener('wo:field-op', window.__woCollect);
          window.addEventListener('wo:chart-elements', window.__woCollect);
          window.addEventListener('wo:coedit-mode', window.__woCollect);
          window.addEventListener('wo:object-op', window.__woCollect);
          window.addEventListener('wo:edit-points', window.__woCollect);
          window.addEventListener('wo:edit-wrap-boundary', window.__woCollect);
          window.addEventListener('wo:macro', window.__woCollect);
          window.addEventListener('wo:macro-manager', window.__woCollect);
          window.addEventListener('wo:header-field', window.__woCollect);
          window.addEventListener('wo:style-from-format', window.__woCollect);
          window.addEventListener('wo:print-selection', window.__woCollect);
          window.addEventListener('wo:close-document', window.__woCollect);
          window.addEventListener('wo:paste-special', window.__woCollect);
          window.addEventListener('wo:file-tab', window.__woCollect);
          // WO-native event bus (layout/columns/search/chart): react editor
          // dispatches world-office:* instead of wo:* for these
          window.addEventListener('world-office:page-layout', window.__woCollect);
          window.addEventListener('world-office:columns', window.__woCollect);
          window.addEventListener('world-office:search-state', window.__woCollect);
          window.addEventListener('world-office:chart-element', window.__woCollect);
          window.addEventListener('world-office:chart-type', window.__woCollect);
          window.addEventListener('world-office:chart-update', window.__woCollect);
          window.addEventListener('world-office:doc-language', window.__woCollect);
          // generic ribbon command bus: react editor dispatches wo-command
          // (detail.command) for every control click — op-emitted contracts
          // whose control has no DOM/engine effect (e.g. line-numbers store
          // toggle) assert against it
          window.addEventListener('wo-command', window.__woCollect);
        });
      }

      // 3c. clipboard seed for paste contracts — the browser context has
      // clipboard-read/write permissions (see _boot.cjs); writeText is the
      // only way to get text into the headless system clipboard
      if (ov.seedClipboard) await page.evaluate((t) => navigator.clipboard.writeText(t), ov.seedClipboard);

      // 3d. acceptDialogs: window.confirm() is synchronous and Playwright
      // auto-dismisses (cancel) — register an accept handler around the
      // trigger so close-document contracts can proceed (shortcut.closefile)
      const dlgHandler = (d) => d.accept();
      if (ov.acceptDialogs) page.on('dialog', dlgHandler);

      // 4. trigger — hit-test was proven with elementFromPoint above; the
      // synthetic click keeps the live selection intact (a real mouse click
      // would collapse it before the command handler runs). One retry for
      // cold-boot races (caret not settled, dialog open animation).
      const trigger = () => {
        if (portaled) {
          // item already clicked in the presence/hit-test block above — the
          // selectors below are CSS-only and cannot address portal menuitems
          return Promise.resolve();
        }
        if (key) {
          // keyboard shortcut contract: dispatch a real key chord (handlers
          // listen on #editor — placeCaret focuses it and selects word 1)
          if (!preMenu) placeCaret(page);
          // selection-moved/focus-moved/rev-bump: need BEFORE state
          if ((ov.assertion || {}).kind === 'selection-moved' || (ov.assertion || {}).kind === 'focus-moved' || (ov.assertion || {}).kind === 'rev-bump') {
            return page.evaluate(() => {
              const s = window.getSelection();
              window.__woSel0 = [s.anchorOffset, s.focusOffset, (s.anchorNode && s.anchorNode.data) || (s.anchorNode && s.anchorNode.nodeName) || '', s.isCollapsed, Math.round(window.scrollY)];
              window.__woFocus0 = (document.activeElement && (document.activeElement.id || document.activeElement.tagName)) || '';
              window.__woRev0 = document.querySelector('[data-wo-rev]')?.getAttribute('data-wo-rev') || '';
            }).then(() => page.keyboard.press(key))
              .then(() => ov.post ? sleep(250).then(() => page.evaluate((sel) => { const el = document.querySelector(sel); if (!el) throw new Error('post selector missing: ' + sel); el.click(); }, ov.post)) : null);
          }
          return page.keyboard.press(key)
            .then(() => ov.post ? sleep(250).then(() => page.evaluate((sel) => { const el = document.querySelector(sel); if (!el) throw new Error('post selector missing: ' + sel); el.click(); }, ov.post)) : null);
        }
        if (!preMenu) placeCaret(page);
        if (typeof ov.setValue === 'string') {
          // synthetic-change trigger: <input type=color> / <select> onChange
          // handlers listen for 'change' — a real pick is undrivable
          // headless, so set the value and dispatch change instead of
          // clicking. rev-bump needs the BEFORE snapshot first (select
          // contracts assert the engine applied the value).
          const snapSel = (ov.assertion || {}).kind === 'rev-bump'
            ? page.evaluate(() => {
                window.__woRev0 = document.querySelector('[data-wo-rev]')?.getAttribute('data-wo-rev') || '';
              })
            : Promise.resolve();
          return snapSel.then(() => page.evaluate(({ sel, val }) => {
            const el = document.querySelector(sel);
            if (!el) throw new Error('setValue: control missing ' + sel);
            el.value = val;
            el.dispatchEvent(new Event('change', { bubbles: true }));
          }, { sel: selector, val: ov.setValue }))
            .then(() => ov.post ? sleep(250).then(() => page.evaluate((sel) => { const el = document.querySelector(sel); if (!el) throw new Error('post selector missing: ' + sel); el.click(); }, ov.post)) : null);
        }
        // click contracts for selection-moved/focus-moved/rev-bump need the BEFORE
        // snapshot (Select all, ctx Select, Ctrl+B in canvas mode) - chained, trigger is sync
        const snapFirst = ((ov.assertion||{}).kind==='selection-moved' || (ov.assertion||{}).kind==='focus-moved' || (ov.assertion||{}).kind==='rev-bump')
          ? page.evaluate(() => {
              const s=window.getSelection();
              window.__woSel0=[s.anchorOffset,s.focusOffset,(s.anchorNode&&s.anchorNode.data)||(s.anchorNode&&s.anchorNode.nodeName)||'',s.isCollapsed,Math.round(window.scrollY)];
              window.__woFocus0=(document.activeElement&&(document.activeElement.id||document.activeElement.tagName))||'';
              window.__woRev0=document.querySelector('[data-wo-rev]')?.getAttribute('data-wo-rev')||'';
            })
          : Promise.resolve();
        return snapFirst
          .then(() => page.evaluate((sel) => { const el = document.querySelector(sel); if (!el) throw new Error('no trigger element: ' + sel);
            el.click() }, selector))
          .then(() => ov.post ? sleep(250).then(() => page.evaluate((sel) => { const el = document.querySelector(sel); if (!el) throw new Error('post selector missing: ' + sel); el.click(); }, ov.post)) : null);
      };
      await trigger();
      let effect = await checkEffect(page, ov, ov.assertion || { kind: 'unspecified' });
      if (!(effect && effect.ok) && (ov.assertion || {}).kind !== 'unspecified') {
        await sleep(400);
        await trigger();
        effect = await checkEffect(page, ov, ov.assertion || { kind: 'unspecified' });
      }
      if (ov.acceptDialogs) page.off('dialog', dlgHandler);

      // 5. observe effect
      const effect2 = effect;
      let observed = effect2 ? (effect2.observed || '') : 'no observation';
      let ok = !!(effect2 && effect2.ok);

      // 6. dialog sub-feature audit
      if (ok && ov.assertion && ov.assertion.kind === 'dialog-visible') {
        const audit = await subFeatureAudit(page, ov, ov.assertion.dialogSelector || '.dialog-overlay');
        if (audit.missing.length) {
          ok = false;
          observed += `; missing subFeatures: ${audit.missing.join(', ')}`;
        }
      }

      res.ok = ok;
      res.expected = JSON.stringify(ov.assertion) + (ov.subFeatures ? ` +${ov.subFeatures.length} subFeatures` : '');
      res.observed = observed;
      // 6b. cleanup: optional selector clicked AFTER the effect check — for
      // triggers that persist cross-contract state (applyZoom writes wo-zoom
      // to localStorage, which the next contract's fresh page load re-reads).
      // Unlike `post`, it runs after the observation so it cannot erase it;
      // it restores the default state so later contracts keep their premises
      // regardless of where this row sits in the manifest (order-independent
      // on the output side).
      if (ov.cleanup) {
        await page.evaluate((sel) => { const el = document.querySelector(sel); if (!el) throw new Error('cleanup selector missing: ' + sel); el.click(); }, ov.cleanup);
        await sleep(200);
      }

      // close whatever we opened for the next case
      if (preMenu || ov.post || (ok && ov.assertion.kind === 'dialog-visible')) {
        await page.keyboard.press('Escape').catch(() => {});
        await sleep(150);
      }
    } catch (err) {
      res.ok = false;
      res.observed = 'ERROR: ' + String(err.message || err).slice(0, 160);
    }
    if (!res.ok && !res.xfail) fails++;
    // Protection contracts can leave restrict_editing persisted in the
    // server-side protect state — wedging every later text/format contract
    // into read-only (contentEditable off). Reset it defensively.
    if (/protect|restrict/i.test(res.token || '')) {
      await page.request.post(`${server.base}/api/documents/demo.docx/protect?session=`,
        { data: { restrict_editing: false, password_set: false } }).catch(() => {});
    }
    results.push(res);
    const mark = res.ok ? 'PASS' : (res.xfail ? 'KNOWN-GAP' : 'FAIL');
    console.log(`${mark} ${res.token} (${res.tab}/${res.cls})${res.ok ? '' : ': ' + res.observed}`);
  }

  await browser.close();
  if (server.owned && server.child) server.child.kill('SIGKILL');

  const retargeted = results.filter(r => r.retarget);
  const summary = {
    ranAt: new Date().toISOString(),
    total: results.length,
    pass: results.filter(r => r.ok).length,
    knownGap: results.filter(r => !r.ok && r.xfail && !r.retarget).length,
    retarget: retargeted.length,
    fail: fails,
    results,
  };
  // census drift: OO blueprint controls still without ANY class. covered-
  // cluster rows are classified (deliberately not individually contracted)
  // and are NOT drift. Non-blocking by design (spec: warn, don't gate).
  const drift = manifest.entries.filter(e => e.effektClass === 'unclassified').map(e => e.token);
  summary.unclassified = drift;
  if (drift.length) {
    console.log(`\nWARNING (non-blocking): ${drift.length} census entries still unclassified — parity backlog:`);
    console.log('  ' + drift.join(', '));
  }
  if (retargeted.length) {
    console.log(`\nWARNING (retarget): ${retargeted.length} rows were NOT driven — the served editor is the React canvas editor and does not implement the legacy parity DOM contract (#status/.dialog-overlay/#ctx-menu/data-cmd vocabulary).`);
    console.log('  Each needs a react-port spec (a `contract` block on its word-parity-contracts.json entry) before it can be verified again.');
  }
  fs.writeFileSync(RESULTS, JSON.stringify(summary, null, 1) + '\n');
  console.log(`\ncontract-results: ${summary.pass} pass, ${summary.knownGap} known-gap, ${fails} FAIL -> ${path.basename(RESULTS)}`);
  process.exit(fails ? 1 : 0);
})().catch(e => { console.error('RUNNER FAIL:', e); process.exit(1); });

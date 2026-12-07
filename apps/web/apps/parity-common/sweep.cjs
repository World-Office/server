#!/usr/bin/env node
// parity-common/sweep.cjs — the SHARED per-command parity sweep for the Leptos
// editor ports (visio/sheet/presentation/pdf). Word (ribbon-leptos) has its own
// historical gate/sweep.cjs but emits the SAME PARITY line.
//
// It drives every command-bar control through the real bus and classifies the
// result, then asserts the classification against a per-app register.json.
//
// Classification (the ADR-F4 honesty contract, word's rule applied to the ports):
//   DEAD         "not an engine op yet"      -> a command with no handler
//   err          "... failed — <reason>"     -> the op answered Err
//   ok           "<x> ok ..."                -> a real, verifiable effect
//   other        status changed, none above  -> a real non-"ok" effect (zoom %,
//                                              "panel opened", ...)
//   NO-DISPATCH  status unchanged            -> the click did nothing observable
//
// Parity DEBT (gaps) = DEAD + err-that-is-not-registered-HONEST + refusal-marked
// other. A port op that reports a MISSING CAPABILITY as a freeform Ok("wo-sheet
// has no X host") lands in `other`; that violates ADR-F4 and IS debt. HONEST
// (register.json) marks state-empty commands whose current answer is the EXPECTED
// refusal because the fixture doc lacks the pre-condition (remove-footer on a doc
// with no footer) - those WORK, so they are not debt. Docserver-dependent commands
// read "docserver unreachable" under the static sweep (no docserver) - that is NOT
// debt (word's docroundtrip.sh proves the docserver path); excluded here.
//
// Exit 0 = a clean MEASUREMENT (gaps may exist - that is the parity state the
// campaign closes; the done-gate reads the report). Exit 1 = register-inconsistent
// or a HONEST command now answers ok (the feature was built - un-register it).
//
// Invoked by each app's gate/sweep.sh (or parity-report.sh) with the served URL:
//   NODE_PATH=<nm> node gate/sweep.cjs "http://127.0.0.1:<port>/<dir>/"

'use strict';
const { chromium } = require('playwright');

const CAP_GAP =
  /not implemented|has no\b|no \S+ (host|model|yet|ui)|no remove-|no function-arg|no autofilter|no SheetOp|no text replace|is a .* op —|no pivot model/;
const DOC_DEP = /docserver unreachable|no docserver document|needs the docserver conversion service/;

async function run(cfg) {
  // cfg: { app, url, tabSel, ctrlSel, statusSel, readySubstr, registerPath, resetSel }
  const fs = require('node:fs');
  const path = require('node:path');

  const register = fs.existsSync(cfg.registerPath)
    ? JSON.parse(fs.readFileSync(cfg.registerPath, 'utf8'))
    : { counts: {}, DEAD: {}, NO_DISPATCH: [], HONEST: [] };
  const honest = new Set(register.HONEST ?? []);

  const browser = await chromium.launch({ args: ['--no-sandbox', '--disable-dev-shm-usage'] });
  const ctx = await browser.newContext({
    viewport: { width: 1600, height: 1000 },
    permissions: ['clipboard-read', 'clipboard-write'],
  });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e).split('\n')[0]));

  await page.goto(cfg.url, { waitUntil: 'domcontentloaded', timeout: 30000 });
  // wait for the app's ready status (selector + substring as args - the fn runs
  // in the browser, where `cfg` does not exist)
  await page
    .waitForFunction(
      ([sel, sub]) => (document.querySelector(sel)?.textContent || '').includes(sub),
      [cfg.statusSel, cfg.readySubstr],
      { timeout: 20000 },
    )
    .catch(() => {});

  const tabs = await page.$$eval(cfg.tabSel, (els) =>
    els.map((e) => ({ id: e.id, label: (e.textContent || '').trim() })));

  const rows = [];
  const seen = {};
  let prev = (await page.textContent(cfg.statusSel)) || '';
  for (const tab of tabs) {
    const tabSel = tab.id ? `${cfg.tabSel}#${tab.id}` : `${cfg.tabSel}:has-text("${tab.label}")`;
    await page.click(tabSel, { timeout: 3000 }).catch(() => {});
    await page.waitForTimeout(80);
    const controls = await page.$$eval(cfg.ctrlSel, (els) =>
      els
        .filter((e) => ['BUTTON', 'SELECT', 'INPUT'].includes(e.tagName) && !e.disabled && e.offsetParent !== null)
        .map((e) => ({ id: e.id, tag: e.tagName, type: e.type, title: e.title || '' }))
        .filter((c) => c.id));
    seen[tab.label] = new Set(controls.map((c) => c.id));
    for (const c of controls) {
      const sel = `[id="${c.id}"]`;
      let status = '';
      let how = 'click';
      try {
        if (c.tag === 'SELECT') {
          const v = await page.$eval(sel, (e) =>
            [...e.options].map((o) => o.value).find((x) => x) ?? '');
          await page.selectOption(sel, v);
          how = `select ${v}`;
        } else {
          await page.click(sel, { timeout: 2000 });
        }
        await page
          .waitForFunction(
            (p) => (document.querySelector(p[1])?.textContent || '') !== p[0],
            [prev, cfg.statusSel],
            { timeout: 800 },
          )
          .catch(() => {});
        await page.waitForTimeout(40);
        status = (await page.textContent(cfg.statusSel)) || '';
      } catch (e) {
        status = `SWEEP-ERR ${e.message.split('\n')[0]}`;
      }
      await page.keyboard.press('Escape').catch(() => {});
      await page.click(cfg.resetSel, { position: { x: 60, y: 60 }, timeout: 1500 }).catch(() => {});
      await page.waitForTimeout(40);
      const changed = status !== prev;
      const cls = /not an engine op yet/.test(status)
        ? 'DEAD'
        : / failed — /.test(status)
          ? 'err'
          : /\bok\b/.test(status)
            ? 'ok'
            : changed
              ? 'other'
              : 'NO-DISPATCH';
      rows.push({ tab: tab.label, id: c.id, how, status, cls });
      prev = status;
    }
  }
  await browser.close();

  // verdicts: classification must be consistent with the register (probe is clean)
  const regDead = register.DEAD ?? {};
  const regND = register.NO_DISPATCH ?? [];
  let fail = 0;
  const isGap = (r) =>
    r.cls === 'DEAD' ||
    (r.cls === 'err' && !honest.has(`${r.tab}:${r.id}`)) ||
    (r.cls === 'other' && CAP_GAP.test(r.status) && !DOC_DEP.test(r.status));
  for (const r of rows) {
    const key = `${r.tab}:${r.id}`;
    if (r.status.startsWith('SWEEP-ERR')) { console.log(`FAIL ${key} — ${r.status}`); fail++; continue; }
    const deadRegged = (regDead[r.tab] ?? []).includes(r.id);
    const ndRegged = regND.includes(key);
    if (r.cls === 'DEAD' && !deadRegged) { console.log(`FAIL ${key} — DEAD («${r.status}») not registered`); fail++; }
    else if (r.cls !== 'DEAD' && deadRegged) { console.log(`FAIL ${key} — registered DEAD but answers «${r.status}»`); fail++; }
    else if (r.cls === 'NO-DISPATCH' && !ndRegged) { console.log(`FAIL ${key} — NO-DISPATCH not registered`); fail++; }
    else if (r.cls !== 'NO-DISPATCH' && ndRegged) { console.log(`FAIL ${key} — registered NO-DISPATCH but answers`); fail++; }
    else if (honest.has(key) && r.cls === 'ok') { console.log(`FAIL ${key} — registered HONEST (state-empty) but now answers ok — remove from HONEST`); fail++; }
    else console.log(`${isGap(r) ? 'GAP ' : 'PASS'} ${key} ${r.cls} «${r.status}» (${r.how})`);
  }
  for (const [t, ids] of Object.entries(regDead))
    for (const id of ids) if (!(seen[t] ?? new Set()).has(id)) { console.log(`FAIL ${t}:${id} — registered DEAD but control gone`); fail++; }
  for (const key of regND) { const [t, id] = key.split(':'); if (!(seen[t] ?? new Set()).has(id)) { console.log(`FAIL ${key} — registered NO-DISPATCH but control gone`); fail++; } }

  const counts = {
    controls: rows.length,
    ok: rows.filter((r) => r.cls === 'ok').length,
    err: rows.filter((r) => r.cls === 'err').length,
    dead: rows.filter((r) => r.cls === 'DEAD').length,
    nodispatch: rows.filter((r) => r.cls === 'NO-DISPATCH').length,
    other: rows.filter((r) => r.cls === 'other').length,
  };
  counts.gaps = rows.filter(isGap).length;
  const gapList = rows.filter(isGap).map((r) => `${r.tab}:${r.id} («${r.status.slice(0, 60)}»)`);

  console.log(`PARITY ${cfg.app} controls=${counts.controls} ok=${counts.ok} err=${counts.err} dead=${counts.dead} nodispatch=${counts.nodispatch} gaps=${counts.gaps}`);
  if (gapList.length) console.log(`GAPS ${cfg.app}: ${gapList.join('; ')}`);
  if (errors.length) console.log(`PAGEERRORS ${cfg.app}: ${errors.slice(0, 5).join(' | ')}`);
  return fail === 0 ? 0 : 1;
}

module.exports = { run };
if (require.main === module) {
  const cfg = JSON.parse(process.argv[2]);
  run(cfg).then((rc) => process.exit(rc)).catch((e) => { console.error('SWEEP runtime error —', e.message); process.exit(2); });
}

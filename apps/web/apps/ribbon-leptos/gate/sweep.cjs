// Dead-command register GATE: click EVERY ribbon control on EVERY tab through the real bus and
// assert the `#status` classification per control id against gate/register.json — the baked xfail
// register of the dead commands of this base.
//
// Classification (same rules the register was baked from):
//   DEAD         status is "<command> (not an engine op yet)";
//   NO-DISPATCH  status unchanged from the previous control;
//   err          "<command> failed — <reason>" (honest module Err — alive);
//   ok / other   any other CHANGED status — alive (zoom %, "cut: nothing selected", …).
// Assertions, both directions:
//   - a control that is DEAD (or NO-DISPATCH) but NOT registered → FAIL: a regression, or a new
//     control without a handler — fix the handler or add it to register.json in the same commit;
//   - a control REGISTERED DEAD (or NO-DISPATCH) that now answers → FAIL "remove from register" /
//     "update register.json": the register must stay honest when a command comes alive;
//   - every registered id must still exist in the DOM on its tab;
//   - the per-class counts must equal register.counts exactly;
//   - any pageerror is a FAIL.
// Run:  bash apps/web/apps/ribbon-leptos/gate/sweep.sh   (from anywhere inside the repo)
const { chromium } = require('@playwright/test');
const url = process.argv[2];
const REGISTER = require('./register.json');

let failed = 0;
const log = (m) => { console.log(m); if (m.startsWith('FAIL')) failed++; };

async function run() {
  const browser = await chromium.launch();
  const page = await (await browser.newContext({ viewport: { width: 1600, height: 1000 }, permissions: ["clipboard-read", "clipboard-write"] })).newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.split('\n')[0]));
  // Boot with the rich fixture (tests/fixture/rich-fixture.docx — a running footer, a field
  // TOC and an anchored comment; the ?doc= raw-bytes fetch is the app's own boot path). The
  // commands whose pre-condition lives in the DOCUMENT are then measured DOING their job:
  // remove-footer, update-toc, delete-comment, resolve-comment (and View:macros replays the
  // macro recorded below). A missing fixture must fail loudly — the HONEST ratchet depends
  // on the states being there, so there is no silent fall-back to the blank document.
  await page.goto(`${url}?doc=${encodeURIComponent(new URL('rich-fixture.docx', url).href)}`, { waitUntil: 'networkidle' });
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'ready', null, { timeout: 20000 });
  await page.evaluate(() => window.woSetEditMode(true));
  await page.locator('.page').first().click();
  await page.keyboard.type('sweep');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'insert ok');

  // The fixture's fourth state, the recorded macro, is session state (the engine's recorder
  // lives in the wasm module): record one through the REAL ribbon controls — View ▸
  // record-macro opens the capture window, a real structure op (Home ▸ bullet-list) is
  // captured through the engine dispatch, the next record-macro click closes it.
  await page.click('[role=tab]#tab-view');
  await page.waitForSelector('#record-macro');
  await page.click('#record-macro');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent === 'recording macro', null, { timeout: 5000 });
  await page.click('[role=tab]#tab-home');
  await page.waitForSelector('#bullet-list');
  await page.click('#bullet-list');
  await page.waitForFunction((p) => document.querySelector('#status').textContent !== p, 'recording macro', { timeout: 5000 });
  await page.click('[role=tab]#tab-view');
  await page.waitForSelector('#record-macro');
  await page.click('#record-macro');
  await page.waitForFunction(() => document.querySelector('#status')?.textContent.startsWith('macro recorded'), null, { timeout: 5000 });
  await page.click('[role=tab]#tab-home');
  await page.waitForTimeout(80);

  const tabs = await page.$$eval('[role=tab]', (els) => els.map((e) => ({ id: e.id, label: e.textContent.trim() })));
  const rows = [];
  const seen = {}; // tab label -> Set of control ids present in the DOM
  let prev = await page.textContent('#status');
  for (const tab of tabs) {
    await page.click(`[role=tab]#${tab.id}`);
    await page.waitForTimeout(80);
    // Controls = the bus-dispatching elements. Collected before any click so panels a click
    // opens (font panel, find bar) are not themselves swept.
    const controls = await page.$$eval(
      '#toolbar [id]',
      (els) => els
        .filter((e) => ['BUTTON', 'SELECT', 'INPUT'].includes(e.tagName) && e.getAttribute('role') !== 'tab' && !e.disabled)
        .map((e) => ({ id: e.id, tag: e.tagName, type: e.type, title: e.title || '' })),
    );
    seen[tab.label] = new Set(controls.map((c) => c.id));
    for (const c of controls) {
      const sel = `[id="${c.id}"]`; // no CSS.escape in Node; attribute selector is safe for any id
      let status = '';
      let how = 'click';
      try {
        if (c.tag === 'SELECT') {
          const v = await page.$eval(sel, (e) => [...e.options].map((o) => o.value).find((x) => x) ?? '');
          await page.selectOption(sel, v);
          how = `select ${v}`;
        } else if (c.tag === 'INPUT') {
          await page.click(sel);
        } else {
          await page.click(sel, { timeout: 2000 });
        }
        // Wait until the status MOVES (a dead control costs the full timeout), never a fixed sleep:
        // on a loaded machine a fixed 70 ms flakes both ways.
        await page
          .waitForFunction((p) => document.querySelector('#status').textContent !== p, prev, { timeout: 800 })
          .catch(() => {});
        await page.waitForTimeout(40); // settle: a command may write the status twice
        status = (await page.textContent('#status')) ?? '';
      } catch (e) {
        status = `SWEEP-ERR ${e.message.split('\n')[0]}`;
      }
      // Close whatever the click opened and put the caret back in the document.
      await page.keyboard.press('Escape');
      await page.locator('.page').first().click({ position: { x: 60, y: 60 } }).catch(() => {});
      const changed = status !== prev;
      const cls = /not an engine op yet/.test(status)
        ? 'DEAD'
        : / failed — /.test(status)
          ? 'err'
          : / ok\b/.test(status)
            ? 'ok'
            : changed
              ? 'other'
              : 'NO-DISPATCH';
      rows.push({ tab: tab.label, id: c.id, how, status, cls });
      prev = status;
    }
  }
  await browser.close();

  // ── verdicts: exact per-control classification against the register ──
  const regDead = REGISTER.DEAD ?? {};
  const regND = REGISTER['NO-DISPATCH'] ?? [];
  for (const r of rows) {
    const key = `${r.tab}:${r.id}`;
    if (r.status.startsWith('SWEEP-ERR')) {
      log(`FAIL ${key} — the probe could not drive the control (${r.status})`);
      continue;
    }
    const deadRegged = (regDead[r.tab] ?? []).includes(r.id);
    const ndRegged = regND.includes(key);
    if (r.cls === 'DEAD' && !deadRegged)
      log(`FAIL ${key} — DEAD («${r.status}») but not in register.json: give it a handler or add it under DEAD ${r.tab}`);
    else if (r.cls !== 'DEAD' && deadRegged)
      log(`FAIL ${key} — registered DEAD but answers «${r.status}» (${r.cls}) — the command is alive, remove it from register.json DEAD ${r.tab}`);
    else if (r.cls === 'NO-DISPATCH' && !ndRegged)
      log(`FAIL ${key} — NO-DISPATCH (status unchanged) but not in register.json: add it to NO-DISPATCH`);
    else if (r.cls !== 'NO-DISPATCH' && ndRegged)
      log(`FAIL ${key} — registered NO-DISPATCH but answers «${r.status}» (${r.cls}) — update register.json`);
    else
      log(`PASS ${key} ${r.cls} «${r.status}» (${r.how})`);
  }
  // The register is honest in the other direction too: everything registered must still exist.
  for (const tab of Object.keys(regDead))
    for (const id of regDead[tab])
      if (!(seen[tab] ?? new Set()).has(id))
        log(`FAIL ${tab}:${id} — registered DEAD but the control no longer exists on the ${tab} tab — remove it from register.json`);
  for (const key of regND) {
    const [tab, id] = key.split(':');
    if (!(seen[tab] ?? new Set()).has(id))
      log(`FAIL ${key} — registered NO-DISPATCH but the control no longer exists on the ${tab} tab — update register.json`);
  }

  // ── counts must equal the register exactly (any DEAD→alive flip shows here too) ──
  const counts = { controls: rows.length, DEAD: 0, err: 0, ok: 0, other: 0, 'NO-DISPATCH': 0 };
  for (const r of rows) counts[r.cls]++;
  const rc = REGISTER.counts ?? {};
  log(`${counts.controls === rc.controls ? 'PASS' : 'FAIL'} controls ${counts.controls} === register ${rc.controls}`);
  for (const k of ['DEAD', 'err', 'ok', 'other', 'NO-DISPATCH'])
    log(`${counts[k] === rc[k] ? 'PASS' : 'FAIL'} ${k} ${counts[k]} === register ${rc[k]}`);
  for (const e of errors) log(`FAIL pageerror — ${e}`);
  // uniform parity line (the same shape the 4 ports print via parity-common/sweep.cjs):
  // gaps = DEAD + err that is NOT a registered HONEST state-empty refusal. The HONEST
  // set (register.json) holds commands whose current answer is the EXPECTED refusal
  // because the fixture doc lacks the pre-condition (remove-footer on a doc with no
  // footer, macros with nothing recorded, ...) - they WORK, so they are not debt.
  const honest = new Set(REGISTER.HONEST ?? []);
  const honestErr = rows.filter((r) => r.cls === 'err' && honest.has(`${r.tab}:${r.id}`)).length;
  log(`PARITY ribbon-leptos controls=${counts.controls} ok=${counts.ok} err=${counts.err} dead=${counts.DEAD} nodispatch=${counts['NO-DISPATCH']} gaps=${(counts.err - honestErr) + counts.DEAD}`);
  for (const r of rows)
    if (honest.has(`${r.tab}:${r.id}`) && r.cls === 'ok')
      log(`FAIL ${r.tab}:${r.id} — registered HONEST (state-empty) but now answers ok — remove it from register.json HONEST`);
  log(failed ? `MODULE: ${failed} FAILED` : 'MODULE OK');
}

run()
  .then(() => process.exit(failed ? 1 : 0))
  .catch((e) => {
    console.error('SWEEP runtime error — ' + e.message);
    process.exit(1);
  });

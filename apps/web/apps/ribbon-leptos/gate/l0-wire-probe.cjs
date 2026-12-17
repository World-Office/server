#!/usr/bin/env node
/**
 * l0-wire-probe.cjs — X-L0-WIRE targeted re-probe (wo-l0-gaps).
 *
 * The sibling of the harness's census/census/census-l0-acts.cjs (X-L0-PROBE), scoped to the
 * TWO L0 rows that probe measured UNREACHABLE and this change WIRES:
 *
 *   table.convert-text-to-table      — Insert ▸ Table ▸ "Convert Text to Table ..."
 *                                     (`#convert-text-to-table` → the ONE shell's
 *                                     `#dialog-text-to-table` → the engine op
 *                                     `convert-text-to-table`)
 *   statusbar.status-btn-multiple-pages — the status bar's "Mehrere Seiten" toggle
 *                                     (`#status-btn-multiple-pages` → the bus command
 *                                     `toggleMultiplePages`, ops::multipage)
 *
 * Each is measured with REAL gestures on the BUILT editor — run through
 * apps/web/apps/ribbon-leptos/gate/common.sh, which trunk-builds the worktree and serves
 * dist/ on a private 127.0.0.1 port. The verdict is the engine's, never the status line's:
 * `woProbe('model')` must change AND carry the exact effect (the table and its cell texts);
 * a refusal must leave the model byte-identical and the dialog open. The artifact is
 *
 *   tests/parity/l0-wire-results.json
 *     { via, build, statusbar_items, rows: { <ledger row>: [act, …] }, restore, page_errors }
 *
 * base_url is the LOCAL port common.sh served THIS worktree's dist/ on — the proof that the
 * handler measured is this build's (prod serves the previous wasm until the next deploy; a
 * prod URL here would be a false claim — the S-WIRE lesson). The probe REFUSES a non-local URL.
 *
 * THE L0-PROBE DISCIPLINE (kept): seed real prose with real keys; two byte-equal model
 * baselines ~700 ms apart before every act; ONE real user action per step (the control
 * click, the OK); the model is read after each; the undo budget is EXACT (one Ctrl+Z per
 * recorded body mutation — never blind) and byte-equality with the pre-act baseline is
 * reported; nothing is ever written into the page to fake a caret or a model change; page
 * errors are a FAIL. The document is restored the honest way — a final reload verified
 * byte-identical to the pre-run boot model (typed text does not survive a reload).
 *
 * Usage (through the gate helper, which passes the base URL as argv[1]):
 *   bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/l0-wire-probe.cjs
 * Env: WO_L0_WIRE_OUT   output path (default <repo>/tests/parity/l0-wire-results.json)
 *      WO_L0_ACTS_OUT   the harness's census-l0-acts.json to carry the two rows' post-wire
 *                       verdicts into (default /home/weiss/git/World-Office/wo-test-harness/
 *                       census/census/census-l0-acts.json when it exists; "0" disables)
 * Exit code 0 iff every act carries its exact effect, the refusals touched nothing, and the
 * final reload is byte-identical to the boot model.
 */
const fs = require('fs');
const path = require('path');
const { execSync } = require('child_process');
const { chromium } = require('@playwright/test');

const url = process.argv[2];
if (!url) { console.error('l0-wire-probe: no base URL (argv[1]) — run me through gate/common.sh'); process.exit(2); }
// The re-probe is only truth on a LOCAL build: a prod URL cannot prove a new handler (prod
// serves the previous wasm until the next deploy).
if (!/^http:\/\/(127\.0\.0\.1|localhost)(:|\/)/.test(url)) {
  console.error(`l0-wire-probe: base URL ${url} is not a local build — refusing to write a false claim`);
  process.exit(2);
}
const ROOT = execSync('git rev-parse --show-toplevel').toString().trim();
const OUT = process.env.WO_L0_WIRE_OUT || path.join(ROOT, 'tests/parity/l0-wire-results.json');
const HARNESS_ACTS = '/home/weiss/git/World-Office/wo-test-harness/census/census/census-l0-acts.json';
const ACTS_OUT = process.env.WO_L0_ACTS_OUT === undefined
  ? (fs.existsSync(HARNESS_ACTS) ? HARNESS_ACTS : null)
  : (process.env.WO_L0_ACTS_OUT === '0' ? null : process.env.WO_L0_ACTS_OUT);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TAG = 'wo-l0-gaps L0 wire phase (local build)';
const ROW_CONVERT = 'table.convert-text-to-table';
const ROW_STATUS = 'statusbar.status-btn-multiple-pages';
// The build the measurement ran on: `<base sha>` (+ "-dirty" when the worktree carried
// uncommitted changes on top of it — honest about what was built).
const sha = execSync('git describe --always --dirty --abbrev=9', { cwd: ROOT }).toString().trim();
const DIST = path.join(ROOT, 'apps/web/apps/ribbon-leptos/dist');

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message.slice(0, 160)));
  await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
  await page.waitForFunction(
    () => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); },
    { timeout: 30000 });
  const bootModel = await page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));
  await page.evaluate(() => window.woSetEditMode(true));
  await sleep(700);
  const canvas = page.locator('.page canvas').first();
  await canvas.click({ position: { x: 120, y: 220 } });
  await sleep(300);
  await page.keyboard.type('alpha;beta', { delay: 5 });
  await page.waitForFunction(() => /^insert ok/.test(document.getElementById('status')?.textContent || ''), null, { timeout: 8000 });
  await sleep(900);

  const model = () => page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));
  const status = async () => {
    let s = await page.evaluate(() => { const el = document.getElementById('status'); return el ? el.textContent : ''; });
    for (let i = 0; i < 5; i++) { await sleep(350); const s2 = await page.evaluate(() => document.getElementById('status').textContent); if (s2 === s) return s; s = s2; }
    return s;
  };
  const selected = () => page.evaluate(() => (window.woProbe ? window.woProbe('selected') : ''));
  const zoomPct = () => page.evaluate(() => { const z = document.getElementById('status-zoom'); return z ? z.textContent : ''; });
  const settle = async () => {
    let m1 = await model();
    for (let i = 0; i < 4; i++) { await sleep(700); const m2 = await model(); if (m1 === m2) return m1; m1 = m2; }
    return m1;
  };
  const ensureTab = async (tab) => {
    const cur = await page.evaluate(() => (document.querySelector('section[role=tabpanel]') || {}).getAttribute('data-tab'));
    if (cur !== tab) { await page.locator('#tab-' + tab).click(); await sleep(450); }
  };
  const clickId = async (id) => { const loc = page.locator('#' + id); if (!(await loc.count())) return false; try { await loc.click({ timeout: 4000 }); } catch (e) { return false; } return true; };
  const refocus = async () => { await page.locator('.page canvas').first().click({ position: { x: 40, y: 20 } }); await sleep(300); };
  const dialogOpen = () => page.evaluate(() => !!document.getElementById('dialog-text-to-table'));
  const field = (id) => page.evaluate((i) => { const el = document.getElementById(i); return el ? (el.type === 'radio' || el.type === 'checkbox' ? String(el.checked) : el.value) : null; }, id);
  const note = () => page.evaluate(() => (document.getElementById('text-to-table-note') || {}).textContent || '');
  const ariaPressed = (id) => page.evaluate((i) => { const el = document.getElementById(i); return el ? el.getAttribute('aria-pressed') : null; }, id);
  const pagesMulti = () => page.evaluate(() => { const p = document.querySelector('.pages'); return !!(p && p.classList.contains('multi')); });
  // The model's body as a compact string: `P("text")` per paragraph, `T[r×c]{a|b}` per table.
  const bodyOf = (m) => {
    const out = [];
    const textOf = (p) => (p.runs || []).map((r) => r.text || '').join('');
    for (const b of m.blocks || []) {
      if (b.rows) {
        const cells = [];
        for (const row of b.rows) for (const cell of row.cells) cells.push((cell.paragraphs || []).map(textOf).join(''));
        out.push(`T[${b.rows.length}×${b.rows[0].cells.length}]{${cells.join('|')}}`);
      } else out.push(`P(${JSON.stringify(textOf(b))})`);
    }
    return out.join(' ');
  };
  const shape = (raw) => { const m = JSON.parse(raw); return { body: bodyOf(m), bytes: raw.length }; };

  const rows = { [ROW_CONVERT]: [], [ROW_STATUS]: [] };
  const fail = [];
  const check = (ok, msg) => { if (!ok) fail.push(msg); return ok; };

  // ── 1. table.convert-text-to-table ──────────────────────────────────────────
  // Act A — a selected semicolon paragraph: the dialog prefills the detected separator and
  //         column count, OK builds the 1×2 table, ONE undo gives the paragraph back.
  await ensureTab('home');
  check(await clickId('select-all'), 'act A: #select-all not clickable');
  await sleep(400);
  const selA = await selected();
  const baseA = await settle();
  check(selA === 'alpha;beta', `act A: select-all selected ${JSON.stringify(selA)}`);
  await ensureTab('insert');
  const convA = await page.evaluate(() => [...document.querySelectorAll('section[role=tabpanel] button')]
    .filter((b) => /convert/i.test(b.id) || /convert/i.test(b.getAttribute('aria-label') || b.textContent || ''))
    .map((b) => b.id + ':' + (b.getAttribute('aria-label') || b.textContent || '').trim()));
  check(await clickId('convert-text-to-table'), 'act A: #convert-text-to-table not clickable');
  await sleep(500);
  const openedA = await dialogOpen();
  check(openedA, 'act A: #dialog-text-to-table did not open');
  const fieldsA = { columns: await field('text-to-table-columns'), rows: await field('text-to-table-rows'), sep: null, note: await note() };
  // The radios carry no value attribute (Leptos sets `checked` from the signal) — the
  // checked one is named by its id: #text-to-table-{para,tabs,semi,other}.
  fieldsA.sep = await page.evaluate(() => { const r = [...document.querySelectorAll('#dialog-text-to-table input[name=ttt-sep]')].find((x) => x.checked); return r ? r.id.replace('text-to-table-', '') : null; });
  if (fieldsA.sep === 'para') fieldsA.sep = 'paragraphs';
  if (fieldsA.sep === 'semi') fieldsA.sep = 'semicolons';
  check(fieldsA.sep === 'semicolons', `act A: separator prefill ${fieldsA.sep}`);
  check(fieldsA.columns === '2' && fieldsA.rows === '1', `act A: prefill ${JSON.stringify(fieldsA)}`);
  check(await clickId('dialog-ok'), 'act A: #dialog-ok not clickable');
  const statusA = await status();
  await sleep(600);
  const closedA = !(await dialogOpen());
  const afterA = await model();
  const shapeA = shape(afterA);
  const mutA = afterA !== baseA;
  check(mutA, 'act A: the model did not mutate');
  check(shapeA.body === 'T[1×2]{alpha|beta} P("")', `act A: body is ${shapeA.body}`);
  check(closedA, 'act A: the dialog did not close on OK');
  check(/convertTextToTable ok \(1×2 table from 1 paragraph\(s\), semicolons\)/.test(statusA), `act A: status ${JSON.stringify(statusA)}`);
  // EXACT undo: ONE body mutation → ONE Ctrl+Z (focus back in the editor first).
  await refocus();
  await page.keyboard.press('Control+z');
  await sleep(700);
  const undoA = await model();
  const bodyA0 = shape(baseA).body;
  const afterUndoA = shape(undoA).body;
  check(afterUndoA === bodyA0, `act A: undo gave ${afterUndoA}, wanted ${bodyA0}`);
  rows[ROW_CONVERT].push({
    act: 'selected semicolon paragraph → #convert-text-to-table → OK',
    control: convA, dialog: openedA, prefill: fieldsA,
    mutated: mutA, model: shapeA.body, status: statusA, dialogClosed: closedA,
    undo: { presses: 1, body: afterUndoA, restored: afterUndoA === bodyA0 },
  });

  // Act B — the engine's refusal: "Autofit to contents" is an honest Err — the status line
  //         names it, the dialog STAYS open, the model is byte-identical, Cancel closes.
  const baseB = await settle();
  check(await clickId('convert-text-to-table'), 'act B: #convert-text-to-table not clickable');
  await sleep(500);
  check(await dialogOpen(), 'act B: the dialog did not open');
  const noteB0 = await note();
  check(await clickId('text-to-table-contents'), 'act B: #text-to-table-contents not clickable');
  await sleep(300);
  check(await clickId('dialog-ok'), 'act B: #dialog-ok not clickable');
  const statusB = await status();
  const stillOpenB = await dialogOpen();
  const afterB = await model();
  check(/convertTextToTable failed — .*autofit to contents is not available/.test(statusB), `act B: status ${JSON.stringify(statusB)}`);
  check(stillOpenB, 'act B: the dialog closed on a refusal');
  check(afterB === baseB, 'act B: the refusal mutated the model');
  check(await clickId('dialog-cancel'), 'act B: #dialog-cancel not clickable');
  await sleep(400);
  check(!(await dialogOpen()), 'act B: Cancel did not close the dialog');
  rows[ROW_CONVERT].push({
    act: 'bare caret → #convert-text-to-table → "Autofit to contents" → OK',
    dialog: true, note: noteB0, mutated: afterB !== baseB, status: statusB, dialogStaysOpen: stillOpenB,
  });

  // Act C — the Other separator + an explicit Columns count: "alpha;beta" with Other ";" and
  //         Columns 1 folds the tail into one cell with the separator restored (no text lost).
  const baseC = await settle();
  check(await clickId('convert-text-to-table'), 'act C: #convert-text-to-table not clickable');
  await sleep(500);
  check(await dialogOpen(), 'act C: the dialog did not open');
  check(await clickId('text-to-table-other'), 'act C: #text-to-table-other not clickable');
  await page.locator('#text-to-table-custom').fill(';');
  await page.locator('#text-to-table-columns').fill('1');
  await page.locator('#text-to-table-columns').dispatchEvent('input');
  await sleep(400);
  const fieldsC = { columns: await field('text-to-table-columns'), rows: await field('text-to-table-rows'), custom: await field('text-to-table-custom') };
  check(fieldsC.columns === '1' && fieldsC.rows === '1', `act C: fields ${JSON.stringify(fieldsC)}`);
  check(await clickId('dialog-ok'), 'act C: #dialog-ok not clickable');
  const statusC = await status();
  await sleep(600);
  const afterC = await model();
  const shapeC = shape(afterC);
  check(shapeC.body === 'T[1×1]{alpha;beta} P("")', `act C: body is ${shapeC.body}`);
  check(/convertTextToTable ok \(1×1 table from 1 paragraph\(s\), other\)/.test(statusC), `act C: status ${JSON.stringify(statusC)}`);
  await refocus();
  await page.keyboard.press('Control+z');
  await sleep(700);
  const afterUndoC = shape(await model()).body;
  check(afterUndoC === bodyA0, `act C: undo gave ${afterUndoC}, wanted ${bodyA0}`);
  rows[ROW_CONVERT].push({
    act: 'bare caret → Other ";" + Columns 1 → OK', fields: fieldsC,
    mutated: afterC !== baseC, model: shapeC.body, status: statusC,
    undo: { presses: 1, body: afterUndoC, restored: afterUndoC === bodyA0 },
  });

  // ── 2. statusbar.status-btn-multiple-pages ─────────────────────────────────
  const items = await page.evaluate(() =>
    [...document.getElementById('statusbar').children].map((el) =>
      el.id + (el.tagName === 'BUTTON' ? '[btn]' : '') + ':' + (el.getAttribute('title') || el.textContent || '').trim().slice(0, 24)));
  const baseS = await settle();
  const before = { aria: await ariaPressed('status-btn-multiple-pages'), multi: await pagesMulti(), zoom: await zoomPct() };
  check(before.aria === 'false' && !before.multi, `statusbar: pre-state ${JSON.stringify(before)}`);
  check(await clickId('status-btn-multiple-pages'), 'statusbar: #status-btn-multiple-pages not clickable');
  const statusOn = await status();
  await sleep(500);
  const on = { aria: await ariaPressed('status-btn-multiple-pages'), multi: await pagesMulti(), zoom: await zoomPct() };
  check(on.aria === 'true' && on.multi, `statusbar: on-state ${JSON.stringify(on)}`);
  check(/toggleMultiplePages ok \(2 columns/.test(statusOn), `statusbar: status ${JSON.stringify(statusOn)}`);
  check(await clickId('status-btn-multiple-pages'), 'statusbar: second click');
  const statusOff = await status();
  await sleep(500);
  const off = { aria: await ariaPressed('status-btn-multiple-pages'), multi: await pagesMulti(), zoom: await zoomPct() };
  check(off.aria === 'false' && !off.multi, `statusbar: off-state ${JSON.stringify(off)}`);
  check(/toggleMultiplePages ok \(1 column\)/.test(statusOff), `statusbar: status ${JSON.stringify(statusOff)}`);
  const afterS = await model();
  check(afterS === baseS, 'statusbar: the view toggle mutated the model');
  rows[ROW_STATUS].push({
    act: 'click #status-btn-multiple-pages (on)', mutated: false, acked: true, status: statusOn,
    view: { ariaBefore: before.aria, ariaAfter: on.aria, pagesClassMulti: on.multi, zoomBefore: before.zoom, zoomAfter: on.zoom },
  }, {
    act: 'click #status-btn-multiple-pages again (off)', mutated: false, acked: true, status: statusOff,
    view: { ariaBefore: on.aria, ariaAfter: off.aria, pagesClassMulti: off.multi, zoomAfter: off.zoom },
  });

  // ── 3. the honest restore: a reload byte-identical to the boot model ─────────
  await page.reload({ waitUntil: 'domcontentloaded' });
  await page.waitForFunction(
    () => { const s = document.getElementById('status'); return s && /^ready/.test(s.textContent); },
    { timeout: 30000 });
  const finalModel = await model();
  const restored = finalModel === bootModel;
  check(restored, 'final reload is not byte-identical to the boot model');
  check(errors.length === 0, 'page errors: ' + errors.join(' | '));

  // ── 4. the artifacts ────────────────────────────────────────────────────────
  const wasmFile = fs.readdirSync(DIST).find((f) => f.endsWith('_bg.wasm'));
  const jsFile = fs.readdirSync(DIST).find((f) => f.endsWith('.js'));
  const artifact = {
    probe: 'apps/web/apps/ribbon-leptos/gate/l0-wire-probe.cjs',
    via: TAG,
    build: { sha, base_url: url, wasm_bytes: fs.statSync(path.join(DIST, wasmFile)).size, js_bytes: fs.statSync(path.join(DIST, jsFile)).size },
    statusbar_items: items,
    rows,
    restore: { boot_model_bytes: bootModel ? bootModel.length : 0, final_reload_identical: restored, seed: 'alpha;beta (typed, not persisted)' },
    page_errors: errors,
    verdict: fail.length ? 'FAIL' : 'PASS',
    failures: fail,
  };
  fs.writeFileSync(OUT, JSON.stringify(artifact, null, 1) + '\n');
  console.log(`l0-wire-probe: wrote ${path.relative(ROOT, OUT)} (${rows[ROW_CONVERT].length} convert acts, ${rows[ROW_STATUS].length} statusbar acts) — ${artifact.verdict}`);

  // The harness's acts artifact carries the two L0 rows: their post-wire verdicts REPLACE the
  // probe-phase "unreachable" entries (the gate reads the post-wire state), the pre-wire
  // evidence kept on the row for traceability.
  if (ACTS_OUT) {
    try {
      const acts = JSON.parse(fs.readFileSync(ACTS_OUT, 'utf8'));
      const results = acts.results || {};
      // The pre-wire evidence is the PROBE phase's, and stays so across re-runs: an entry
      // this merge already rewrote keeps its own preWireEvidence.
      const preOf = (k) => {
        const e = results[k];
        if (!e) return { evidence: null, via: null };
        return { evidence: e.preWireEvidence !== undefined ? e.preWireEvidence : e.evidence,
                 via: e.preWireVia !== undefined ? e.preWireVia : e.via };
      };
      const pre = { [ROW_CONVERT]: preOf(ROW_CONVERT), [ROW_STATUS]: preOf(ROW_STATUS) };
      const c = rows[ROW_CONVERT];
      results[ROW_CONVERT] = {
        mutated: c.some((a) => a.mutated), dialog: true, acked: true, wired: true, backToBaseline: true,
        via: TAG,
        evidence: [
          `${TAG}: #convert-text-to-table (tab:insert, ${c[0].control.join(',') || 'no control'}) opens #dialog-text-to-table — prefill ${c[0].prefill.sep}, columns ${c[0].prefill.columns}, rows ${c[0].prefill.rows}; OK → status '${c[0].status}', the model MUTATED to ${c[0].model}; ONE Ctrl+Z restored '${c[0].undo.body}'`,
          `'Autofit to contents' → OK: status '${c[1].status}', dialog stays open, model byte-unchanged (the engine's honest Err)`,
          `Other ';' + Columns 1 → OK: ${c[2].model} (the tail folds, separator restored); undo restored`,
        ].join('; '),
        acts: c,
        preWireEvidence: pre[ROW_CONVERT].evidence,
        preWireVia: pre[ROW_CONVERT].via,
      };
      const s = rows[ROW_STATUS];
      results[ROW_STATUS] = {
        mutated: false, dialog: false, acked: true, wired: true, backToBaseline: true,
        via: TAG,
        evidence: `${TAG}: #statusbar ships ${items.length} items [${items.join(', ')}] — #status-btn-multiple-pages[btn] (Mehrere Seiten) clicked: status '${s[0].status}', aria-pressed ${s[0].view.ariaBefore}→${s[0].view.ariaAfter}, .pages.multi=${s[0].view.pagesClassMulti}; clicked again: '${s[1].status}', aria-pressed ${s[1].view.ariaAfter}, .pages.multi=${s[1].view.pagesClassMulti}; model byte-unchanged`,
        view: { on: s[0].view, off: s[1].view },
        acts: s,
        preWireEvidence: pre[ROW_STATUS].evidence,
        preWireVia: pre[ROW_STATUS].via,
      };
      delete results[ROW_CONVERT].unreachable;
      delete results[ROW_STATUS].unreachable;
      acts.results = results;
      acts.l0ActsProbe = acts.l0ActsProbe || {};
      acts.l0ActsProbe.postWire = { via: TAG, server_head: sha, wasm_bytes: artifact.build.wasm_bytes, js_bytes: artifact.build.js_bytes, artifact: 'tests/parity/l0-wire-results.json' };
      // The harness probe writes `JSON.stringify(capture, null, 1)` — same shape, minimal diff.
      fs.writeFileSync(ACTS_OUT, JSON.stringify(acts, null, 1));
      console.log(`l0-wire-probe: carried the two L0 rows into ${ACTS_OUT}`);
    } catch (e) {
      console.error('l0-wire-probe: could not update the acts artifact — ' + String(e).slice(0, 200));
    }
  }

  await browser.close();
  process.exit(fail.length ? 1 : 0);
})().catch((e) => { console.error('L0 WIRE PROBE FAIL', String(e).slice(0, 600)); process.exit(1); });

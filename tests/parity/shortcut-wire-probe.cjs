#!/usr/bin/env node
/**
 * shortcut-wire-probe.cjs — S-WIRE targeted re-probe (wo-shortcut-core).
 *
 * The sibling of the harness's census/census-wo-shortcuts.cjs (S-PROBE), scoped to the OO
 * shortcut combos the editor now WIRES (ribbon-leptos src/ribbon/shortcuts.rs): it measures
 * each one with REAL trusted key events (Playwright page.keyboard.press → CDP) on the BUILT
 * editor — run through apps/web/apps/ribbon-leptos/gate/common.sh, which trunk-builds the
 * worktree and serves dist/ on a local port — and writes
 * tests/parity/shortcut-wire-results.json:
 *
 *   [{ combo, type, wired, mutated, dialog, evidence, base_url, build }, …]
 *
 * base_url is the LOCAL 127.0.0.1 port common.sh served the worktree's dist/ on — the proof
 * that the handler measured is THIS build's (prod still serves the previous wasm; a prod URL
 * here would be a false claim).
 *
 * mutated = woProbe('model') changed; dialog = the S-PROBE's visible-chrome class (no model
 * change, but the visible surface changed — a panel opened, or the zoom rescaled the pages);
 * the evidence names WHAT changed, so a "dialog" row is never read as a modal it is not.
 *
 * THE S-PROBE DISCIPLINE (kept to the letter): seed real prose with real keys; settle two
 * byte-equal model baselines ~700 ms apart with an identical chrome fingerprint (caret and
 * `.sel` overlays excluded — they are input state, not surfaces); per-combo prep with real
 * keys/clicks, every prep mutation COUNTED; ONE trusted press; then EXACT undo — never blind,
 * an empty-stack Ctrl+Z deletes one trailing character (measured) — back to the pre-combo
 * model, then back to the pre-prep model, the seed verified intact; every surface the combo
 * opened is closed before the next combo. The page is never reloaded mid-probe.
 *
 * DEPLOY-TIME TRUTH: this artifact is measured on the worktree build. Prod serves the previous
 * build until the next deploy; the harness ledger promotes these rows only after that deploy
 * re-measures them on prod. Nothing here claims the ledger moved.
 *
 * Usage (through the gate helper, which passes the base URL as argv[1]):
 *   bash apps/web/apps/ribbon-leptos/gate/common.sh tests/parity/shortcut-wire-probe.cjs
 * Env: WO_WIRE_OUT  output path (default <repo>/tests/parity/shortcut-wire-results.json)
 * Exit code 0 iff every wired combo acted (mutated || dialog) and the document was restored.
 */
const fs = require('fs');
const path = require('path');
const { chromium } = require('@playwright/test');

const url = process.argv[2];
if (!url) { console.error('shortcut-wire-probe: no base URL (argv[1]) — run me through gate/common.sh'); process.exit(2); }
// The re-probe is only truth on a LOCAL build: a prod URL cannot prove a new handler (prod
// serves the previous wasm until the next deploy).
if (!/^http:\/\/(127\.0\.0\.1|localhost)(:|\/)/.test(url)) { console.error(`shortcut-wire-probe: base URL ${url} is not a local build — refusing to write a false claim`); process.exit(2); }
const ROOT = path.resolve(__dirname, '..', '..');
const OUT = process.env.WO_WIRE_OUT || path.join(ROOT, 'tests/parity/shortcut-wire-results.json');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TAG = 'wo-shortcut-core S-WIRE re-probe (worktree build)';
const SEED_TEXT = 'Shortcut wire probe.';
// The build the measurement ran on: `<base sha>` (+ "-dirty" when the worktree carried
// uncommitted changes on top of it — honest about what was built).
const sha = require('child_process').execSync('git describe --always --dirty --abbrev=9', { cwd: ROOT }).toString().trim();

// The wired table (shortcuts.rs BINDINGS) with the prep each combo needs to be ABLE to act —
// the same lesson the S-PROBE learned per combo (a collapsed caret makes a format combo a
// genuine noop): select-all before the font-size combos; a bold run to copy + a non-bold
// tail selection for paste-format; a zoomed-out view for Ctrl+0; a collapsed caret for the
// inserts. Panels run LAST so an open surface never leaks into a later baseline.
const COMBOS = [
  { combo: 'Ctrl+BracketRight', type: 'IncreaseFontSize', prep: 'select-all' },
  { combo: 'Ctrl+BracketLeft', type: 'DecreaseFontSize', prep: 'select-all' },
  { combo: 'Ctrl+Shift+P', type: 'InsertPageNumber', prep: 'caret' },
  { combo: 'Alt+Semicolon', type: 'HorizontalEllipsis', prep: 'caret' },
  { combo: 'Ctrl+Alt+V', type: 'PasteFormat', prep: 'copy-format' },
  { combo: 'Ctrl+0', type: 'Zoom100', prep: 'zoom-out' },
  // The panels focus their own input on open, so a second press would not reach the bridge:
  // Escape closes each from wherever the focus is (their window listeners).
  { combo: 'Ctrl+Shift+H', type: 'OpenCommentsPanel', prep: 'caret' },
  { combo: 'Ctrl+Alt+Q', type: 'OpenChatPanel', prep: 'caret' },
];
const toPW = (c) => c.split('+').map((x) => (x === 'Ctrl' ? 'Control' : x)).join('+');

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
  await page.waitForFunction(
    () => { const s = document.getElementById('status'); return s && /^(ready|engine)/.test(s.textContent); },
    { timeout: 30000 });
  await page.evaluate(() => window.woSetEditMode(true));
  await sleep(700);
  // Canvas click → the hidden #ime-bridge textarea takes the focus (the ONE keydown surface).
  const canvas = page.locator('.page canvas').first();
  await canvas.click({ position: { x: 120, y: 220 } });
  await sleep(300);
  await page.keyboard.type('Wire probe alpha beta gamma delta epsilon. ', { delay: 5 });
  await page.keyboard.type(SEED_TEXT + ' ', { delay: 5 });
  await sleep(900);

  const model = () => page.evaluate(() => (window.woProbe ? window.woProbe('model') : null));
  const status = () => page.evaluate(() => { const s = document.getElementById('status'); return s ? s.textContent : ''; });
  const zoomPct = () => page.evaluate(() => { const z = document.getElementById('status-zoom'); return z ? z.textContent : ''; });
  const selected = () => page.evaluate(() => (window.woProbe ? window.woProbe('selected') : ''));
  // The S-PROBE's chrome fingerprint, verbatim in spirit: every visible element's
  // tag#id.class@rect, caret/.sel/blink overlays excluded.
  const chrome = () => page.evaluate(() => {
    const vis = [];
    for (const e of document.querySelectorAll('body *')) {
      if (e.id === 'ime-bridge' || e.id === 'ime-out') continue;
      const cls = typeof e.className === 'string' ? e.className : '';
      if (/\bcaret\b|\bsel\b|sel-|blink/i.test(cls + ' ' + e.id)) continue;
      const r = e.getBoundingClientRect();
      if (!r.width || !r.height) continue;
      const st = getComputedStyle(e);
      if (st.visibility === 'hidden' || st.display === 'none') continue;
      vis.push(e.tagName + '#' + (e.id || '') + '.' + cls + '@' +
        Math.round(r.x) + ',' + Math.round(r.y) + ',' + Math.round(r.width) + 'x' + Math.round(r.height));
    }
    return vis.join('|');
  });
  const pageRect = () => page.evaluate(() => {
    const r = document.querySelector('.page').getBoundingClientRect();
    return Math.round(r.width) + 'x' + Math.round(r.height);
  });
  const openSurfaces = () => page.evaluate(() => {
    const names = [];
    for (const e of document.querySelectorAll('.ops-panel.open, #dialog-overlay, #wo-left-panel.open')) names.push(e.id || e.className);
    return names.join(',');
  });
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      const m1 = await model(); const c1 = await chrome();
      await sleep(700);
      const m2 = await model(); const c2 = await chrome();
      if (m1 === m2 && c1 === c2) return { m1, c1 };
      await sleep(600);
    }
    return { m1: await model(), c1: await chrome() };
  };
  const seedIntact = async () => (await model()).includes(SEED_TEXT);
  // EXACT undo budget — NEVER blind: press Ctrl+Z exactly as many times as real mutations
  // were recorded (the combo's, then the prep's), each after a canvas click put the bridge
  // back in focus. Measured on this build (and on the ribbon's own #increase-font-size path,
  // so NOT a shortcut artefact): undoing a ranged fontSize apply undoes the size but ALSO
  // eats one trailing character — so byte-equality with the baseline is reported, not
  // asserted; what IS asserted is that the seed prose survives (else it is retyped).
  const undoCount = async (n) => {
    for (let i = 0; i < n; i++) {
      await canvas.click({ position: { x: 130, y: 240 } });
      await sleep(150);
      await page.keyboard.press('Control+z');
      await sleep(600);
    }
  };
  const repairSeed = async () => {
    // last-resort doc restoration with real keys: retype the seed prose over a select-all
    await canvas.click({ position: { x: 130, y: 240 } });
    await sleep(150);
    await page.keyboard.press('Control+a');
    await sleep(250);
    await page.keyboard.type('Wire probe alpha beta gamma delta epsilon. ' + SEED_TEXT + ' ', { delay: 4 });
    await sleep(800);
  };
  const collapseCaret = async () => {
    // A canvas click collapses any selection and puts the bridge back in focus.
    await canvas.click({ position: { x: 130, y: 240 } });
    await sleep(300);
  };
  const closeSurfaces = async () => {
    // Both panels close on Escape from wherever the focus is (their own window listeners).
    if (await openSurfaces()) {
      await page.keyboard.press('Escape');
      await sleep(400);
    }
  };

  const results = [];
  let failed = 0;
  const fail = (msg) => { failed++; console.log('FAIL ' + msg); };

  for (const c of COMBOS) {
    console.log(`\n== ${c.combo} (${c.type}) — prep: ${c.prep}`);
    const m0 = await model(); // pre-prep model: everything is undone back to this
    let prepNote = '';
    let prepMutations = 0;
    let initialZoom = '';

    // ---- prep (real keys/clicks; each mutation counted) ----
    await collapseCaret();
    if (c.prep === 'copy-format') {
      // Give the painter something real to copy: bold the FIRST word of the seed run, then
      // arm the painter with the caret inside that bold run (the ribbon's Copy style — the
      // OO Ctrl+Alt+C arm is deliberately not wired: see shortcuts.rs docs).
      await page.keyboard.press('Home'); await sleep(150);
      for (let i = 0; i < 4; i++) { await page.keyboard.press('Shift+ArrowRight'); await sleep(80); }
      const headSel = await selected();
      if (headSel !== 'Wire') fail(`copy-format prep: expected "Wire" selected, got ${JSON.stringify(headSel)}`);
      await page.keyboard.press('Control+b'); await sleep(500);
      prepMutations += 1;
      const sBold = await status();
      if (!/^key b ok/.test(sBold)) fail(`copy-format prep: Ctrl+B status ${JSON.stringify(sBold)}`);
      // Back INTO the bold run (after Ctrl+B the caret sits on the selection's end edge, in
      // the plain run — the format-painter gate's measured quirk).
      await page.keyboard.press('ArrowLeft'); await sleep(200);
      await page.click('#copy-style'); await sleep(500);
      const sArm = await status();
      if (!/^copyStyle ok \(armed: /.test(sArm)) fail(`copy-format prep: painter not armed — status ${JSON.stringify(sArm)}`);
      // Select the plain TAIL of the line: the range the copied bold is painted onto.
      await page.keyboard.press('End'); await sleep(150);
      for (let i = 0; i < 4; i++) { await page.keyboard.press('Shift+ArrowLeft'); await sleep(80); }
      prepNote = `first word bolded (Ctrl+B), painter armed via #copy-style (${sArm.slice(0, 40)}…), plain tail selected ${JSON.stringify(await selected())}`;
    } else if (c.prep === 'zoom-out') {
      // Zoom100 is only visible from a zoomed view: one real status-bar step down first.
      initialZoom = await zoomPct();
      await page.click('#status-zoom-out'); await sleep(500);
      const zoomed = await zoomPct();
      if (initialZoom === zoomed) fail(`zoom-out prep: the readout did not move (${initialZoom})`);
      prepNote = `zoom ${initialZoom} → ${zoomed} via #status-zoom-out, .page ${await pageRect()}`;
    }

    // ---- baseline ----
    const { m1, c1 } = await settle();
    if (c.prep === 'select-all') {
      await page.keyboard.press('Control+a'); // real select-all, immediately before
      await sleep(250);
    }
    const s1 = await status();
    const rect1 = await pageRect();

    // ---- ONE trusted press ----
    await page.keyboard.press(toPW(c.combo));
    await sleep(750); // reflow settle (scheduleReflow debounce)

    // ---- verdict ----
    const m2 = await model(); const c2 = await chrome(); const s2 = await status();
    const mutated = m2 !== m1;
    const dialog = !mutated && c2 !== c1;
    let evidence;
    if (mutated) {
      evidence = `${TAG}: trusted key ${c.combo} → ${c.type} mutated the document` +
        (prepNote ? ` [prep: ${prepNote}]` : '') + ` — woProbe('model') changed, status ${JSON.stringify(s2)}`;
    } else if (dialog) {
      const fresh = await page.evaluate((before) => {
        const now = [];
        for (const e of document.querySelectorAll('body *')) {
          if (e.id === 'ime-bridge' || e.id === 'ime-out') continue;
          const cls = typeof e.className === 'string' ? e.className : '';
          if (/\bcaret\b|\bsel\b|sel-|blink/i.test(cls + ' ' + e.id)) continue;
          const r = e.getBoundingClientRect();
          if (!r.width || !r.height) continue;
          const st = getComputedStyle(e);
          if (st.visibility === 'hidden' || st.display === 'none') continue;
          now.push(e.tagName + '#' + (e.id || '') + '.' + cls);
        }
        const was = new Set(before.split('|').map((s) => s.split('@')[0]));
        return now.filter((k) => !was.has(k)).slice(0, 6).join(', ');
      }, c1);
      evidence = `${TAG}: trusted key ${c.combo} → ${c.type} changed the visible surface (no model change)` +
        (prepNote ? ` [prep: ${prepNote}]` : '') +
        ` — new visible: ${fresh || '(none new; existing elements resized)'}; .page ${rect1} → ${await pageRect()}` +
        (c.combo === 'Ctrl+0' ? `; #status-zoom ${await zoomPct()}` : '') +
        `; open surfaces: ${await openSurfaces() || 'none'}; status ${JSON.stringify(s2)}`;
    } else {
      evidence = `${TAG}: trusted key ${c.combo} → ${c.type} did NOT act` +
        (prepNote ? ` [prep: ${prepNote}]` : '') +
        ` — model byte-unchanged, chrome unchanged, status ${JSON.stringify(s1)} → ${JSON.stringify(s2)}`;
    }
    console.log(`   mutated=${mutated} dialog=${dialog} status=${JSON.stringify(s2)}`);
    console.log('   ' + evidence);

    // ---- restore prod for its users: EXACT undo budget (the combo's mutation(s), then the
    // prep's — never one press more), close every surface the combo opened, put the zoom
    // back, verify the seed prose survived (retype it if anything ate it). ----
    await closeSurfaces();
    await undoCount(mutated ? 1 : 0);
    await undoCount(prepMutations);
    if (c.prep === 'zoom-out' && (await zoomPct()) !== initialZoom) {
      // Ctrl+0 landed on 100 %; step back to the view the probe opened with.
      const back = initialZoom.replace('%', '') - 100;
      for (let i = 0; i < Math.abs(back) / 10; i++) { await page.click(back < 0 ? '#status-zoom-out' : '#status-zoom-in'); await sleep(150); }
    }
    let seedOk = await seedIntact();
    let repaired = false;
    if (!seedOk) { await repairSeed(); repaired = true; seedOk = await seedIntact(); }
    const leftOpen = await openSurfaces();
    if (leftOpen) fail(`${c.combo}: surface(s) left open after cleanup: ${leftOpen}`);
    if (!seedOk) fail(`${c.combo}: the seed text could not be restored`);
    const undoneExact = (await model()) === m0; // reported, not asserted (the fontSize undo quirk above)
    if (c.prep === 'zoom-out' && (await zoomPct()) !== initialZoom) fail(`${c.combo}: zoom not restored (${await zoomPct()} ≠ ${initialZoom})`);
    // A collapsed caret for the next combo (a selection is state the next baseline excludes,
    // but the next prep expects a caret).
    await collapseCaret();
    console.log(`   seedIntact=${seedOk} repaired=${repaired} undoneExact=${undoneExact} openSurfaces=${(await openSurfaces()) || 'none'}`);

    results.push({
      combo: c.combo,
      type: c.type,
      wired: true,
      mutated,
      dialog,
      evidence: evidence.slice(0, 400),
      status: s2.slice(0, 120),
      restored: seedOk,
      repaired,
      undoneExact,
      prep: prepNote || c.prep,
    });
    if (!mutated && !dialog) fail(`${c.combo} is wired but did not act on re-probe`);
  }

  await browser.close();

  // The artifact is a top-level ARRAY of rows — the deploy-time truth the gate and the
  // harness ledger read ({combo, type, wired, mutated, dialog, evidence} + provenance).
  const NOTE = 'Deploy-time truth: measured on the worktree build, not prod. Prod serves the previous build until the next deploy; the harness ledger (census/census/census-wo-acts.json) promotes these rows only after that deploy re-measures them on prod — this artifact does NOT claim the ledger moved. dialog = the S-PROBE visible-chrome class (a panel opened / the zoom rescaled the pages), not necessarily a modal; the evidence names what changed.';
  const capturedAt = new Date().toISOString();
  const artifact = results.map((r) => ({
    combo: r.combo,
    type: r.type,
    wired: r.wired,
    mutated: r.mutated,
    dialog: r.dialog,
    evidence: r.evidence,
    status: r.status,
    restored: r.restored,
    repaired: r.repaired,
    undoneExact: r.undoneExact,
    prep: r.prep,
    base_url: url,
    via: TAG,
    build: sha,
    capturedAt,
    note: NOTE,
  }));
  fs.mkdirSync(path.dirname(OUT), { recursive: true });
  fs.writeFileSync(OUT, JSON.stringify(artifact, null, 1) + '\n');
  const acting = results.filter((r) => r.mutated || r.dialog).length;
  console.log(`\nshortcut-wire-probe: ${acting}/${results.length} wired combos act (mutated ${results.filter((r) => r.mutated).length}, dialog ${results.filter((r) => r.dialog).length}); page errors: ${errors.length}; artifact ${path.relative(ROOT, OUT)}`);
  if (errors.length) { console.log('PAGE ERRORS:\n  ' + errors.join('\n  ')); failed++; }
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error('WIRE PROBE FAIL', String(e && e.stack || e).slice(0, 600)); process.exit(1); });

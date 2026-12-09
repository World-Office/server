// Gate probe for the OO dialog contract (DD-SEARCH). One run per dialog:
//   WO_DIALOG=<dialog> node gate/dialog-contract.cjs <base-url>
// (gate/dialogs.sh wraps it: trunk release build + serve + this probe).
//
// The golden is gate/dialogs/oo-contract.json (per dialog: oo view, locale prefix, title,
// `fields` [{key,label,kind,wo,via?}], `deferred` [{key,label,reason}], `entries` (how a user
// reaches it in OO), `open` [[step,...],...] (the REAL-click steps this probe replays),
// `oo_key_count`, `status` pending|shipped).
//
// For a dialog that is not `shipped` this prints
//   PASS <dialog> not shipped yet (declared pending)
// and exits 0. A shipped dialog must:
//   1. open through the contract's `open` steps with REAL clicks (never internals),
//   2. show every fields[*].wo element, visible, with its label equal to the OO label
//      case-insensitively (`<label for>`, aria-label, button text; `via: "placeholder"`
//      checks the input's placeholder, `via: "title:N"` opens through open[N] and reads the
//      dialog title) — one PASS/FAIL line per field; fields + deferred == oo_key_count;
//      every deferred entry carries a reason; no undeclared form field inside the dialog,
//   3. run the dialog's behaviour probe (search is inlined below),
//   4. treat any page error as a FAIL; exit 1 on any FAIL,
//   5. write one row into tests/parity/dialog-contract-results.json (DETERMINISTIC — no
//      timestamps; the row is MERGED, never dropping another dialog's row).
const path = require('path');
const fs = require('fs');
const { chromium } = require('@playwright/test');

const url = process.argv[2];
const DIALOG = process.env.WO_DIALOG || 'search';
const GOLDEN = JSON.parse(
  fs.readFileSync(path.join(__dirname, 'dialogs', 'oo-contract.json'), 'utf8'),
);
const spec = GOLDEN.dialogs[DIALOG];
// gate/ → ribbon-leptos → apps → web → repo root
const RESULTS = path.join(__dirname, '..', '..', '..', '..', '..', 'tests', 'parity',
  'dialog-contract-results.json');

(async () => {
  if (!spec) {
    console.log(`FAIL ${DIALOG}: not in the golden`);
    process.exit(1);
  }

  // ── a dialog that is not shipped yet: the golden declares it pending ─────────────────────
  if (spec.status !== 'shipped') {
    console.log(`PASS ${DIALOG} not shipped yet (declared pending)`);
    writeRow({
      fields_total: spec.oo_key_count,
      covered: 0,
      deferred: (spec.deferred || []).map((d) => d.key),
      missing: [],
      undeclared: [],
      behaviour: 'pass',
      checks: 1,
      notes: 'not shipped yet (declared pending)',
    });
    process.exit(0);
  }

  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));

  let failed = 0;
  let checks = 0;
  const check = (name, ok, detail = '') => {
    checks++;
    if (!ok) failed++;
    console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`);
  };
  const covered = [];
  const missing = [];
  const undeclared = [];

  const modelTexts = () =>
    page.evaluate(() => {
      const m = JSON.parse(window.woProbe('model'));
      return (m.blocks || [])
        .filter((b) => b.kind === 'paragraph' || b.runs)
        .map((p) => (p.runs || []).map((r) => r.text).join(''));
    });

  // ── boot ──────────────────────────────────────────────────────────────────────────────────
  await page.goto(url, { waitUntil: 'networkidle' });
  await page.waitForFunction(
    () => document.querySelector('#status')?.textContent === 'ready',
    null,
    { timeout: 30000 },
  );
  await page.click('[role=tab]#tab-home');

  // The behaviour document: "the cat and the hat" + Enter + "The end" (2 paragraphs).
  await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
  await page.keyboard.type('the cat and the hat');
  await page.waitForFunction(
    () => document.querySelector('#status')?.textContent === 'insert ok',
    null,
    { timeout: 8000 },
  );
  await page.keyboard.press('Enter');
  await page.waitForFunction(
    (p) => document.querySelector('#status')?.textContent !== p,
    'insert ok',
    { timeout: 8000 },
  );
  await page.keyboard.type('The end');
  await page.waitForFunction(
    () => document.querySelector('#status')?.textContent === 'insert ok',
    null,
    { timeout: 8000 },
  );

  const overlay = () => page.locator('#dialog-overlay');
  const dialogBox = () => page.locator(`#dialog-${DIALOG}`);

  // Open the dialog the way a user does: the contract's REAL-click steps.
  const openVia = async (i) => {
    if ((await overlay().count()) > 0) {
      await page.keyboard.press('Escape');
      await overlay().waitFor({ state: 'detached', timeout: 8000 });
    }
    for (const step of spec.open[i]) await page.click(step);
    await overlay().waitFor({ state: 'visible', timeout: 8000 });
    await dialogBox().waitFor({ state: 'visible', timeout: 8000 });
  };

  // ── 1+2. open through open[0], then the contract ──────────────────────────────────────────
  if (!spec.open.length) {
    check('the golden declares real-click open steps', false, 'open is empty for a shipped dialog');
  } else {
    await openVia(0);
    check(
      `opens on ${JSON.stringify(spec.open[0])}`,
      true,
      `title="${await page.locator('#dialog-title').textContent()}"`,
    );
    await runContract();
    await runBehaviour();
  }

  // ── 4. page errors ────────────────────────────────────────────────────────────────────────
  check('no page errors', errors.length === 0, errors.slice(0, 3).join(' | '));

  await browser.close();
  writeRow({
    fields_total: spec.oo_key_count,
    covered: covered.length,
    deferred: (spec.deferred || []).map((d) => d.key),
    missing,
    undeclared,
    behaviour: failed === 0 ? 'pass' : 'fail',
    checks,
    notes: '',
  });
  process.exit(failed === 0 ? 0 : 1);

  // ── the contract: every field present, visible, and labelled like OO ─────────────────────
  async function runContract() {
    const fields = spec.fields || [];
    const deferred = spec.deferred || [];
    check(
      `fields (${fields.length}) + deferred (${deferred.length}) == oo_key_count (${spec.oo_key_count})`,
      fields.length + deferred.length === spec.oo_key_count,
      'a dropped field cannot hide',
    );
    check(
      'every deferred entry has a reason',
      deferred.every((d) => typeof d.reason === 'string' && d.reason.trim().length > 0),
      deferred.map((d) => d.key).join(','),
    );

    const main = fields.filter((f) => !(f.via || '').startsWith('title:'));
    const titleVariants = fields.filter((f) => (f.via || '').startsWith('title:'));

    await openVia(0);
    for (const f of main) await checkField(f);
    for (const f of titleVariants) {
      await openVia(parseInt(f.via.slice(6), 10));
      await checkField(f);
    }
    await openVia(0); // back to the full dialog for the behaviour probe

    // No undeclared form fields: every input/select/textarea inside the dialog must be one
    // of the contract's wo selectors (a dead field cannot sneak in).
    const declared = new Set(fields.map((f) => f.wo));
    const dom = await dialogBox().evaluate((box) => {
      const ids = [];
      for (const el of box.querySelectorAll('input, select, textarea')) {
        ids.push(el.id ? '#' + el.id : '(no id)');
      }
      return ids;
    });
    for (const sel of dom) {
      if (!declared.has(sel) && !undeclared.includes(sel)) undeclared.push(sel);
    }
    check(
      'no undeclared fields in the dialog DOM',
      undeclared.length === 0,
      undeclared.join(','),
    );
  }

  async function checkField(f) {
    const el = page.locator(f.wo);
    const n = await el.count();
    if (n !== 1 || !(await el.first().isVisible())) {
      missing.push(f.label);
      check(`field ${f.label}`, false, `${n} element(s) match ${f.wo}${n === 1 ? ' (invisible)' : ''}`);
      return;
    }
    const want = String(f.label).trim().toLowerCase();
    const got = await labelText(el, f);
    const ok = got.some((t) => String(t || '').trim().toLowerCase() === want);
    if (ok) covered.push(f.label);
    else missing.push(f.label);
    check(`field ${f.label}`, ok, `labels=[${got.map((t) => JSON.stringify(t)).join(', ')}]`);
  }

  async function labelText(el, f) {
    const via = f.via || '';
    if (via === 'placeholder') {
      return [await el.getAttribute('placeholder')];
    }
    if (via.startsWith('title:')) {
      return [await page.locator('#dialog-title').textContent()];
    }
    const out = [];
    if (f.wo.startsWith('#')) {
      const lbl = page.locator(`label[for="${f.wo.slice(1)}"]`);
      if ((await lbl.count()) > 0) out.push(await lbl.first().textContent());
    }
    out.push(await el.getAttribute('aria-label'));
    const info = await el.evaluate((e) => ({ tag: e.tagName, type: e.getAttribute('type') }));
    if (info.tag === 'BUTTON' || info.tag === 'OPTION') out.push(await el.textContent());
    if (info.tag === 'SELECT') out.push(await el.evaluate((s) => s.selectedOptions[0]?.textContent || ''));
    return out;
  }

  // ── the behaviour probe for `search` ──────────────────────────────────────────────────────
  async function runBehaviour() {
    if (DIALOG !== 'search') return; // later dialog tasks add their probes here
    const count = () => page.textContent('#find-count');
    const selected = () => page.evaluate(() => window.woProbe('selected'));
    const waitCount = (t) =>
      page.waitForFunction(
        (c) => document.querySelector('#find-count')?.textContent === c,
        t,
        { timeout: 8000 },
      );

    // opened via #replace: the dialog is titled "Find and replace"
    check(
      'replace opens "Find and replace"',
      (await page.locator('#dialog-title').textContent()) === 'Find and replace',
    );

    // 'the' → 1 of 3, first match selected
    await page.fill('#find-what', 'the');
    await waitCount('1 of 3');
    check(`typing 'the' counts 3 and selects the first`, (await count()) === '1 of 3' && (await selected()) === 'the',
      `count=${await count()} selected=${JSON.stringify(await selected())}`);

    // Next → 2 of 3
    await page.click('#find-next');
    await waitCount('2 of 3');
    check(`Next jumps to the second match`, (await count()) === '2 of 3', await count());

    // Case sensitive → 1 of 2
    await page.check('#find-case');
    await waitCount('1 of 2');
    check(`Case sensitive recounts to 2`, (await count()) === '1 of 2', await count());

    // Replace with 'a' → 1 of 1, paragraph 1 "a cat and the hat", paragraph 2 untouched
    await page.fill('#replace-with', 'a');
    await page.click('#replace-once');
    await waitCount('1 of 1');
    let texts = await modelTexts();
    check(
      `Replace rewrites the selected match only`,
      (await count()) === '1 of 1' && texts[0] === 'a cat and the hat' && texts[1] === 'The end',
      `count=${await count()} paras=${JSON.stringify(texts)}`,
    );

    // Replace all → 0 of 0
    await page.click('#replace-all');
    await waitCount('0 of 0');
    texts = await modelTexts();
    check(
      `Replace all rewrites every match`,
      (await count()) === '0 of 0' && texts[0] === 'a cat and a hat',
      `count=${await count()} paras=${JSON.stringify(texts)}`,
    );

    // Undo → text back (the engine's one undo step; Ctrl+Z works while the dialog is open)
    await page.keyboard.press('Control+z');
    await page.waitForFunction(
      () => {
        const m = JSON.parse(window.woProbe('model'));
        return (m.blocks?.[0]?.runs || []).map((r) => r.text).join('') === 'a cat and the hat';
      },
      null,
      { timeout: 8000 },
    );
    check('Undo (Ctrl+Z in the dialog) restores the text', true);

    // Escape → the dialog closes and the selection collapses
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);

    // Reopen → the previous term kept
    await page.click('#replace');
    await overlay().waitFor({ state: 'visible', timeout: 8000 });
    const kept = await page.locator('#find-what').inputValue();
    check(`reopening keeps the previous term`, kept === 'the', JSON.stringify(kept));
  }

  function writeRow(row) {
    let data = { version: 1, dialogs: {} };
    if (fs.existsSync(RESULTS)) {
      try {
        const parsed = JSON.parse(fs.readFileSync(RESULTS, 'utf8'));
        if (parsed && typeof parsed === 'object') {
          data.version = parsed.version || 1;
          data.dialogs = parsed.dialogs || {};
        }
      } catch {
        /* a corrupt ledger is overwritten with this run's row */
      }
    }
    data.version = 1;
    data.dialogs[DIALOG] = row;
    fs.mkdirSync(path.dirname(RESULTS), { recursive: true });
    fs.writeFileSync(RESULTS, JSON.stringify(data, null, 2) + '\n');
  }
})().catch((e) => {
  console.log(`FAIL ${DIALOG} probe crashed — ${e.message}`);
  process.exit(1);
});

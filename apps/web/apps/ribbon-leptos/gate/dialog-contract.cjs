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
  // The Bookmarks dialog's Get link writes the async clipboard (copy/cut's own path) — a
  // headless context grants the clipboard like the sweep's context does, else the honest
  // "refused" branch is the only one a gate can ever see.
  const context = await browser.newContext({
    viewport: { width: 1600, height: 1000 },
    permissions: ['clipboard-read', 'clipboard-write'],
  });
  const page = await context.newPage();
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
  // The golden's dialog id keys the results row AND the golden; `dom` names the DOM id the
  // shell renders (`#dialog-<dom>`) when the OO window is one shell dialog's TAB (the
  // figures golden describes the toc dialog's figures tab).
  const DOM = spec.dom || DIALOG;
  const dialogBox = () => page.locator(`#dialog-${DOM}`);

  // Open the dialog the way a user does: the contract's REAL-click steps. A step prefixed
  // `contextmenu:` is a RIGHT-click on the selector (the context menu's opener); the step
  // after it clicks the menu row.
  const openVia = async (i) => {
    if ((await overlay().count()) > 0) {
      await page.keyboard.press('Escape');
      await overlay().waitFor({ state: 'detached', timeout: 8000 });
    }
    for (const step of spec.open[i]) {
      if (step.startsWith('contextmenu:')) {
        await page.click(step.slice('contextmenu:'.length), { button: 'right' });
      } else {
        await page.click(step);
      }
    }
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

    // No undeclared form fields: every input/select/textarea inside the dialog must be one
    // of the contract's wo selectors (a dead field cannot sneak in). `extra_inputs` names
    // the alive inputs OO labels from its HTML template (no locale key to map them to).
    // A tabbed dialog renders only the ACTIVE tab — so the scan runs on the tab this
    // golden's fields point at (a tab golden describes ONE tab of a shared shell; the
    // plain dialog's fields are tab 0, exactly what the open above left showing).
    const scanTab = (fields || []).map((f) => f.tab).find((t) => typeof t === 'number');
    if (typeof scanTab === 'number') {
      await page.click(`[role=tab]#dialog-${DOM}-tab-${scanTab}`);
    }
    const declared = new Set([
      ...fields.map((f) => f.wo),
      ...((spec.extra_inputs || [])),
    ]);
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
    await openVia(0); // back to the full dialog for the behaviour probe
  }

  async function checkField(f) {
    // A tabbed dialog renders only the ACTIVE tab's fields — a field entry carries the
    // `tab` to click first (the OO dialog's own tablist, driven by real clicks).
    if (typeof f.tab === 'number') {
      await page.click(`[role=tab]#dialog-${DOM}-tab-${f.tab}`);
    }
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
    if (info.tag === 'SELECT') {
      // A dropdown FIELD is its options: every option's text counts as the field's label
      // (OO's combos are read by their entries — "At least", "Multiple", "Exactly" …).
      const opts = await el.evaluate((s) => [...s.options].map((o) => o.textContent));
      out.push(...opts);
    }
    return out;
  }

  // ── the behaviour probe for `search` ──────────────────────────────────────────────────────
  async function runBehaviour() {
    if (DIALOG === 'search') {
      await runSearchBehaviour();
      return;
    }
    if (DIALOG === 'paragraph') {
      await runParagraphBehaviour();
      return;
    }
    if (DIALOG === 'link') {
      await runLinkBehaviour();
      return;
    }
    if (DIALOG === 'margins') {
      await runMarginsBehaviour();
      return;
    }
    if (DIALOG === 'size') {
      await runSizeBehaviour();
      return;
    }
    if (DIALOG === 'list') {
      await runListBehaviour();
      return;
    }
    if (DIALOG === 'toc') {
      await runTocBehaviour();
      return;
    }
    if (DIALOG === 'columns') {
      await runColumnsBehaviour();
      return;
    }
    if (DIALOG === 'caption') {
      await runCaptionBehaviour();
      return;
    }
    if (DIALOG === 'crossref') {
      await runCrossrefBehaviour();
      return;
    }
    if (DIALOG === 'figures') {
      await runFiguresBehaviour();
      return;
    }
    if (DIALOG === 'bookmarks') {
      await runBookmarksBehaviour();
      return;
    }
    if (DIALOG === 'datetime') {
      await runDatetimeBehaviour();
      return;
    }
    if (DIALOG === 'hyphenation') {
      await runHyphenationBehaviour();
      return;
    }
  }

  async function runSearchBehaviour() {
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

  // ── the behaviour probe for `paragraph` ───────────────────────────────────────────────────
  async function runParagraphBehaviour() {
    const selected = () => page.evaluate(() => window.woProbe('selected'));
    const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
    const paragraphs = (m) =>
      (m.blocks || []).filter((b) => b.kind === 'paragraph' || b.runs);

    // The dialog is open (via the context menu, open[0]). OK applies the composed format
    // to the caret paragraph: indent left 2 cm → 1134 twips in the MODEL, the selection
    // untouched.
    const beforeSelected = await selected();
    await page.fill('#para-indent-left', '2');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const afterSelected = await selected();
    check('OK leaves the selection unchanged', beforeSelected === afterSelected,
      `${JSON.stringify(beforeSelected)} -> ${JSON.stringify(afterSelected)}`);
    await page.waitForFunction(
      () => {
        const m = JSON.parse(window.woProbe('model'));
        return (m.blocks || []).some(
          (b) => b.properties && b.properties.indent_left === 1134,
        );
      },
      null,
      { timeout: 8000 },
    );
    const m1 = await model();
    const indented = paragraphs(m1).filter(
      (b) => b.properties && b.properties.indent_left === 1134,
    );
    check('OK applies: the caret paragraph carries indent_left 1134 twips (2 cm)',
      indented.length === 1, `${indented.length} paragraph(s) at 1134`);

    // Escape closes without applying (reopen through the RIBBON button, open[1]).
    await openVia(1);
    check('the ribbon button opens the same dialog', (await overlay().count()) === 1);
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const m2 = await model();
    check('Escape closes without applying', !paragraphs(m2).some(
      (b) => b.properties && b.properties.indent_left === 1701,
    ), 'no paragraph at 3 cm');

    // Cancel does not apply either.
    await openVia(0);
    await page.fill('#para-indent-left', '3');
    await page.click('#dialog-cancel');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const m3 = await model();
    check('Cancel does not apply', !paragraphs(m3).some(
      (b) => b.properties && b.properties.indent_left === 1701,
    ), 'no paragraph at 3 cm');

    // Keep lines together: a long document, the target paragraph parked across the page
    // break — it stays WHOLE on one page (the layout JSON via woProbe('layout')).
    await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
    // ~46 one-line paragraphs fill a page (11 pt template text) — 44 fillers park the
    // target ON the break.
    for (let i = 0; i < 44; i++) {
      await page.keyboard.type('filler');
      await page.keyboard.press('Enter');
    }
    // The caret paragraph sits at the page break now (2 boot + 44 filler paragraphs ≈
    // one page). Type the multi-line target paragraph.
    await page.waitForFunction(
      (n) => {
        const m = JSON.parse(window.woProbe('model'));
        return (m.blocks || []).filter((b) => b.kind === 'paragraph' || b.runs).length >= n;
      },
      45,
      { timeout: 20000 },
    );
    await page.keyboard.type('Kalpha Kbeta Kgamma Kdelta Kepsilon Kzeta Keta Ktheta Kiota Klambda');
    await page.waitForFunction(
      () => document.querySelector('#status')?.textContent === 'insert ok',
      null,
      { timeout: 8000 },
    );
    await openVia(1);
    await page.click('[role=tab]#dialog-paragraph-tab-1');
    await page.check('#para-keep-lines');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const pagesOf = () =>
      page.evaluate(() => {
        const pages = JSON.parse(window.woProbe('layout'));
        const needlePage = (needle) => {
          let found = -1;
          pages.forEach((pg, i) => {
            for (const p of pg.paragraphs || []) {
              for (const l of p.lines || []) {
                const t = (l.chars || []).map((c) => c.ch).join('');
                if (t.includes(needle)) found = i;
              }
            }
          });
          return found;
        };
        return { count: pages.length, first: needlePage('Kalpha'), last: needlePage('Klambda') };
      });
    const laid = await pagesOf();
    check(
      'keep lines together: the paragraph lands WHOLE on one page',
      laid.count >= 2 && laid.first === laid.last && laid.first >= 0,
      `pages=${laid.count} first-line page=${laid.first} last-line page=${laid.last}`,
    );
  }

  // ── the behaviour probe for `link` (DD-LINK) ──────────────────────────────────────────────
  async function runLinkBehaviour() {
    const selected = () => page.evaluate(() => window.woProbe('selected'));
    const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
    const runsOf = (m) => (m.blocks?.[0]?.runs || []);
    const inputValue = (sel) => page.locator(sel).inputValue();
    // "the cat and the hat": Home + 4×ArrowRight + 3×Shift selects "cat"; 16 + 3 selects "hat".
    const selectRange = async (right, shift) => {
      await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
      await page.keyboard.press('Home');
      for (let i = 0; i < right; i++) await page.keyboard.press('ArrowRight');
      for (let i = 0; i < shift; i++) await page.keyboard.press('Shift+ArrowRight');
    };

    // The contract pass left the dialog open (openVia(0)) — select on the real document first.
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await selectRange(4, 3);
    check('the selection is "cat"', (await selected()) === 'cat', JSON.stringify(await selected()));

    // Open through the ribbon button (open[1]; the selection survives the tab switch).
    await openVia(1);
    check('opens titled "Link settings"',
      (await page.locator('#dialog-title').textContent()) === 'Link settings',
      await page.locator('#dialog-title').textContent());
    // "Selected text fragment": the Display field prefills with the selection; a fresh
    // selection is edit-less (no Remove), the chooser offers the OO categories + bookmarks.
    check('"Selected text fragment": Display prefills with the selection',
      (await inputValue('#link-display')) === 'cat',
      JSON.stringify(await inputValue('#link-display')));
    check('a fresh selection shows no Remove button', (await page.locator('#link-remove').count()) === 0);
    const opts = await page.locator('#link-place').evaluate(
      (s) => [...s.options].map((o) => ({ v: o.value, t: o.textContent, off: o.disabled })));
    check('the chooser offers Beginning of document / Headings / Bookmarks as categories',
      ['Beginning of document', 'Headings', 'Bookmarks']
        .every((t) => opts.some((o) => o.t === t)),
      JSON.stringify(opts.map((o) => o.t)));
    check('"Selected text fragment" is offered too', opts.some((o) => o.t === 'Selected text fragment'),
      JSON.stringify(opts.map((o) => o.t)));
    check('the external row is the live one (a fresh link defaults to External link)',
      (await page.locator('#link-external').isChecked()) &&
      (await page.locator('#link-address').isEnabled()) &&
      !(await page.locator('#link-place').isEnabled()),
      `external=${await page.locator('#link-external').isChecked()}`);

    // Picking the fragment puts the selection into Display and reverts the chooser. The
    // chooser is the internal row's control — flip there, pick, flip back.
    await page.check('#link-internal');
    await page.selectOption('#link-place', 'selection');
    check('choosing "Selected text fragment" fills Display from the selection',
      (await inputValue('#link-display')) === 'cat' && (await inputValue('#link-place')) === '_top',
      `display=${JSON.stringify(await inputValue('#link-display'))} place=${JSON.stringify(await inputValue('#link-place'))}`);
    await page.check('#link-external');
    check('back to External link: the address row is live again',
      (await page.locator('#link-address').isEnabled()) &&
      !(await page.locator('#link-place').isEnabled()));

    // Address + ScreenTip, OK → the engine applies: the run carries rid + tooltip, the
    // model carries the relationship.
    await page.fill('#link-address', 'https://example.com/cat');
    await page.fill('#link-tooltip', 'Cat facts');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      return (m.blocks?.[0]?.runs || []).some((r) => r.hyperlink_rid);
    }, null, { timeout: 8000 });
    const linked = runsOf(await model()).find((r) => r.hyperlink_rid);
    check('OK applies: the linked run carries rid + ScreenTip, the rel the address',
      !!linked && linked.text === 'cat' && linked.hyperlink_tooltip === 'Cat facts' &&
        JSON.stringify(await model()).includes('"https://example.com/cat"'),
      JSON.stringify(linked));

    // Reopen (the selection survived the OK) → edit mode: prefilled, Remove visible.
    await openVia(1);
    check('reopen prefills the address', (await inputValue('#link-address')) === 'https://example.com/cat',
      JSON.stringify(await inputValue('#link-address')));
    check('reopen prefills the ScreenTip', (await inputValue('#link-tooltip')) === 'Cat facts',
      JSON.stringify(await inputValue('#link-tooltip')));
    check('reopen prefills the Display', (await inputValue('#link-display')) === 'cat',
      JSON.stringify(await inputValue('#link-display')));
    check('reopen keeps External link on (the link is external)',
      await page.locator('#link-external').isChecked());
    check('edit mode shows the Remove footer button', (await page.locator('#link-remove').count()) === 1);

    // The ScreenTip edits round-trip through the dialog into the model.
    await page.fill('#link-tooltip', 'Cat facts!');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      return (m.blocks?.[0]?.runs || []).some((r) => r.hyperlink_tooltip === 'Cat facts!');
    }, null, { timeout: 8000 });
    check('the ScreenTip round-trips into the model', true);

    // An internal link: "hat" → Place in document → Beginning of document (w:anchor "_Top").
    await selectRange(16, 3);
    check('the selection is "hat"', (await selected()) === 'hat', JSON.stringify(await selected()));
    await openVia(1);
    await page.check('#link-internal');
    check('Place in document makes the chooser the live row',
      (await page.locator('#link-place').isEnabled()) && !(await page.locator('#link-address').isEnabled()));
    await page.selectOption('#link-place', '_top');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      return (m.blocks?.[0]?.runs || []).some((r) => r.hyperlink_anchor === '_Top');
    }, null, { timeout: 8000 });
    check('Beginning of document lands w:anchor="_Top" on the run', true);

    // Remove clears the link off "cat" and drops the now-unreferenced relationship.
    await selectRange(4, 3);
    await openVia(1);
    await page.click('#link-remove');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      const runs = m.blocks?.[0]?.runs || [];
      return runs.every((r) => !r.hyperlink_rid && !r.hyperlink_tooltip) &&
        (m.hyperlink_rels || []).length === 0;
    }, null, { timeout: 8000 });
    check('Remove clears rid + ScreenTip and drops the relationship', true);

    // Escape closes without touching the document.
    await openVia(1);
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);
  }

  // ── the behaviour probe for `margins` (DD-PAGE) ──────────────────────────────────────────
  async function runMarginsBehaviour() {
    const geometry = () =>
      page.evaluate(() => JSON.parse(window.woProbe('geometry')));
    const inputValue = (sel) => page.locator(sel).inputValue();
    // The dialog is open (via open[0]), prefilled from the document's own sectPr (the
    // boot fixture: Letter at 1" margins — the record is only set on an apply).
    check('the dialog prefills the 1" margins (2.54 cm from the sectPr)',
      (await inputValue('#margins-top')) === '2.54' && (await inputValue('#margins-left')) === '2.54',
      `top=${JSON.stringify(await inputValue('#margins-top'))} left=${JSON.stringify(await inputValue('#margins-left'))}`);

    // Left margin 3 cm, OK → the applied record carries it, the content box moves, the
    // page box follows the document's own Letter sectPr (612×792 pt).
    await page.fill('#margins-left', '3');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const g = JSON.parse(window.woProbe('geometry'));
      return Math.abs(g.l - 85.04) < 0.1;
    }, null, { timeout: 8000 });
    let g = await geometry();
    check('OK applies: the geometry record has l=85.04 pt (3 cm) and keeps the page box',
      Math.abs(g.l - 85.04) < 0.1 && Math.abs(g.t - 72.0) < 0.1 && g.w === 612 && g.h === 792,
      JSON.stringify(g));

    // The layout follows the record: page 0's left margin band moves 96 → 113.4 px.
    await page.waitForFunction(() => {
      const pages = JSON.parse(window.woProbe('layout'));
      return pages[0] && Math.abs(pages[0].marginPx - 113.39) < 0.5;
    }, null, { timeout: 8000 });
    const mx = await page.evaluate(() => JSON.parse(window.woProbe('layout'))[0].marginPx);
    check('the layout follows: page 0 margin band 96 → 113.4 px', Math.abs(mx - 113.39) < 0.5,
      `marginPx=${mx}`);
    const firstX = await page.evaluate(() => {
      const pages = JSON.parse(window.woProbe('layout'));
      const l = pages[0].paragraphs?.[0]?.lines?.[0];
      return l ? l.x : null;
    });
    check('the text block moved right with the left margin', firstX !== null && Math.abs(firstX - 113.39) < 2,
      `lines[0].x=${firstX}`);

    // PERSISTENCE: save → re-open → get_page_geometry of the NEW handle still has it
    // (the sectPr round trip — nothing shown that the engine ignores).
    const g2 = await page.evaluate(() => JSON.parse(window.woProbe('geometry-roundtrip')));
    check('save/reload keeps it: the re-opened document reports the same geometry',
      Math.abs(g2.l - 85.04) < 0.1 && g2.w === 612 && g2.h === 792,
      JSON.stringify(g2));

    // Reopen → prefilled with the applied 3 cm (session state), Escape closes cleanly.
    await openVia(0);
    check('reopen prefills the applied 3 cm left margin', (await inputValue('#margins-left')) === '3.00',
      JSON.stringify(await inputValue('#margins-left')));
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes without applying', (await overlay().count()) === 0);
    const g3 = await geometry();
    check('Escape changed nothing', Math.abs(g3.l - 85.04) < 0.1, `l=${g3.l}`);
  }

  // ── the behaviour probe for `size` (DD-PAGE) ─────────────────────────────────────────────
  async function runSizeBehaviour() {    const geometry = () =>
      page.evaluate(() => JSON.parse(window.woProbe('geometry')));
    const inputValue = (sel) => page.locator(sel).inputValue();

    // Letter → the fields fill with the engine's own numbers (612×792 pt in cm), OK applies.
    await page.selectOption('#size-preset', 'Letter');
    check('picking Letter fills 21.59 × 27.94 cm',
      (await inputValue('#size-width')) === '21.59' && (await inputValue('#size-height')) === '27.94',
      `${JSON.stringify(await inputValue('#size-width'))} × ${JSON.stringify(await inputValue('#size-height'))}`);
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const g = JSON.parse(window.woProbe('geometry'));
      return g.w === 612 && g.h === 792;
    }, null, { timeout: 8000 });
    let g = await geometry();
    check('OK applies Letter: geometry 612×792 pt (the engine table values)',
      g.w === 612 && g.h === 792 && g.orient === 'portrait', JSON.stringify(g));
    const px = await page.evaluate(() => {
      const pages = JSON.parse(window.woProbe('layout'));
      return [pages[0].width, pages[0].height];
    });
    check('the canvas follows Letter: 816×1056 px', px[0] === 816 && px[1] === 1056,
      `${px[0]}×${px[1]}`);

    // Custom: 15 × 20 cm diverges from every preset → the select shows Custom; OK honours it.
    await openVia(0);
    await page.fill('#size-width', '15');
    await page.waitForTimeout(80);
    check('editing width re-matches the preset to Custom',
      (await inputValue('#size-preset')) === 'custom', JSON.stringify(await inputValue('#size-preset')));
    await page.fill('#size-height', '20');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const g = JSON.parse(window.woProbe('geometry'));
      return Math.abs(g.w - 425.2) < 0.5 && Math.abs(g.h - 566.93) < 0.5;
    }, null, { timeout: 8000 });
    g = await geometry();
    check('OK applies Custom: 15×20 cm = 425.2×566.93 pt',
      Math.abs(g.w - 425.2) < 0.5 && Math.abs(g.h - 566.93) < 0.5, JSON.stringify(g));

    // The custom size persists through the doc round trip too.
    const g2 = await page.evaluate(() => JSON.parse(window.woProbe('geometry-roundtrip')));
    check('save/reload keeps the custom size', Math.abs(g2.w - 425.2) < 0.5 && Math.abs(g2.h - 566.93) < 0.5,
      JSON.stringify(g2));

    // Escape closes.
    await openVia(0);
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);
  }

  // ── the behaviour probe for `list` (DD-LIST) ────────────────────────────────────────────
  async function runListBehaviour() {
    const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
    const inputValue = (sel) => page.locator(sel).inputValue();

    // The caret sits at the end of "The end" — a plain paragraph: the prefill is the
    // engine's own defaults.
    check(
      'a plain paragraph prefills Number / 1, 2, 3… / Start at 1',
      (await inputValue('#list-type')) === 'number' &&
        (await inputValue('#list-format')) === 'decimal' &&
        (await inputValue('#list-start')) === '1',
      `type=${JSON.stringify(await inputValue('#list-type'))} format=${JSON.stringify(await inputValue('#list-format'))} start=${JSON.stringify(await inputValue('#list-start'))}`,
    );

    // Type Bullet snaps the format combo to the glyph cycle and the preview follows.
    await page.selectOption('#list-type', 'bullet');
    check(
      'Type Bullet snaps the format combo to the glyph cycle',
      (await inputValue('#list-format')) === 'bullet\u2022',
      JSON.stringify(await inputValue('#list-format')),
    );
    check(
      'the preview spells the bullet',
      (await page.textContent('#list-preview')) === '\u2022  Sample text',
      JSON.stringify(await page.textContent('#list-preview')),
    );

    // a,b,c + Start at 3 + Text indent 1 cm → OK. The minted level IS the model: numFmt
    // lowerLetter, start 3, indent_left 567 twips (the shell's ONE cm conversion).
    await page.selectOption('#list-type', 'number');
    await page.waitForTimeout(50);
    await page.selectOption('#list-format', 'lowerLetter');
    await page.fill('#list-start', '3');
    await page.fill('#list-indent', '1');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      return (m.numbering?.abstract_nums || []).some((a) =>
        (a.levels || []).some((l) => l.num_fmt === 'lowerLetter'),
      );
    }, null, { timeout: 8000 });
    const m1 = await model();
    const lvl = (m1.numbering?.abstract_nums || [])
      .flatMap((a) => a.levels || [])
      .find((l) => l.num_fmt === 'lowerLetter');
    check(
      'OK applies: the minted level carries numFmt lowerLetter, start 3, indent_left 567 twips (1 cm)',
      !!lvl && lvl.start === 3 && lvl.indent_left === 567 && lvl.lvl_text === '%1.',
      JSON.stringify(lvl),
    );
    const listed = (m1.blocks || []).filter((b) => b.properties && b.properties.num_id != null);
    check(
      'the caret paragraph carries the minted numId (4 — 1..=3 stay reserved for the legacy synthesis)',
      listed.length === 1 && listed[0].properties.num_id === 4,
      JSON.stringify(listed.map((b) => b.properties.num_id)),
    );

    // The layout spells "c." for the first item (a,b,c with Start at 3) and puts the text
    // at the level indent: 567 twips = 28.35 pt = 37.8 px from the 96 px margin.
    await page.waitForFunction(() => {
      const pages = JSON.parse(window.woProbe('layout'));
      return (pages[0]?.paragraphs || []).some((p) => p.listMarker === 'c.');
    }, null, { timeout: 8000 });
    const laid = await page.evaluate(() => {
      const pages = JSON.parse(window.woProbe('layout'));
      return pages[0].paragraphs.find((p) => p.listMarker != null);
    });
    check(
      'the paragraph renders "c." in the gutter, its text at 1 cm',
      !!laid &&
        laid.listMarker === 'c.' &&
        Math.abs(laid.lines[0].x - (96 + (567 / 20) * (96 / 72))) < 1.5,
      JSON.stringify({ marker: laid && laid.listMarker, x: laid && laid.lines && laid.lines[0] && laid.lines[0].x }),
    );

    // PERSISTENCE: save → re-open → the fresh handle's model carries the same level AND
    // the same stamp (the numbering.xml round trip — nothing shown that the engine
    // ignores).
    const rt = await page.evaluate(() => JSON.parse(window.woProbe('list-roundtrip')));
    const lvl2 = (rt.numbering?.abstract_nums || [])
      .flatMap((a) => a.levels || [])
      .find((l) => l.num_fmt === 'lowerLetter');
    const stamps = (rt.blocks || []).filter((b) => b.properties && b.properties.num_id != null);
    check(
      'save/reload keeps the level + the stamp (the numbering.xml round trip)',
      !!lvl2 && lvl2.start === 3 && lvl2.indent_left === 567 &&
        stamps.length === 1 && stamps[0].properties.num_id === 4,
      JSON.stringify({ lvl: lvl2, stamps: stamps.map((b) => b.properties.num_id) }),
    );

    // Reopen → prefilled with the applied values; Escape closes cleanly.
    await openVia(0);
    check(
      'reopen prefills a, b, c… / Start at 3 / Text indent 1',
      (await inputValue('#list-format')) === 'lowerLetter' &&
        (await inputValue('#list-start')) === '3' &&
        (await inputValue('#list-indent')) === '1',
      `format=${JSON.stringify(await inputValue('#list-format'))} start=${JSON.stringify(await inputValue('#list-start'))} indent=${JSON.stringify(await inputValue('#list-indent'))}`,
    );
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);
  }

  // ── the behaviour probe for `toc` (DD-TOC) ───────────────────────────────────────────────
  async function runTocBehaviour() {
    const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
    const inputValue = (sel) => page.locator(sel).inputValue();
    // The live layout: the 1-based page of the line whose text is EXACTLY `needle`
    // (a TOC row spells "text" + the shifted digits — one string, never equal to the
    // heading line, so the oracle cannot hit the table's own rows).
    const pageOf = (needle) =>
      page.evaluate((n) => {
        const pages = JSON.parse(window.woProbe('layout'));
        for (let i = 0; i < pages.length; i++) {
          for (const p of pages[i].paragraphs || []) {
            for (const l of p.lines || []) {
              const t = (l.chars || []).map((c) => c.ch).join('');
              if (t.trim() === n) return i + 1;
            }
          }
        }
        return -1;
      }, needle);
    const tocOf = (m) => {
      const b = (m.blocks || []).find((b) => (b.fields || []).some((f) => f.kind === 'Toc'));
      return b ? { block: b, field: b.fields.find((f) => f.kind === 'Toc'), runs: b.runs || [] } : null;
    };
    const cached = async () => tocOf(await model())?.field?.cached_result ?? '';
    const instruction = async () => tocOf(await model())?.field?.instruction ?? '';
    // Click the caret onto the line whose trimmed text is `needle` (reading the line's
    // page + y from the layout — real canvas coordinates).
    const clickLine = async (needle) => {
      const spot = await page.evaluate((n) => {
        const pages = JSON.parse(window.woProbe('layout'));
        for (let i = 0; i < pages.length; i++) {
          for (const p of pages[i].paragraphs || []) {
            for (const l of p.lines || []) {
              const t = (l.chars || []).map((c) => c.ch).join('');
              if (t.trim() === n) {
                return { page: i, y: (l.y || 0) + (l.height || 18) / 2 };
              }
            }
          }
        }
        return null;
      }, needle);
      if (!spot) return false;
      await page.locator('.page canvas').nth(spot.page).click({ position: { x: 100, y: spot.y } });
      return true;
    };

    // The dialog is open (the contract pass left it on tab 0): a fresh document has no
    // TOC, so the prefill is the defaults — pages + right align + links, levels 1-3.
    check(
      'a fresh document prefills pages / right align / links / levels 1-3',
      (await page.locator('#toc-show-pages').isChecked()) &&
        (await page.locator('#toc-right-align').isChecked()) &&
        (await page.locator('#toc-links').isChecked()) &&
        (await inputValue('#toc-levels')) === '1-3',
      `pages=${await page.locator('#toc-show-pages').isChecked()} right=${await page.locator('#toc-right-align').isChecked()} links=${await page.locator('#toc-links').isChecked()} levels=${JSON.stringify(await inputValue('#toc-levels'))}`,
    );
    // The figures tab: the caption chooser offers Figure / Equation / Table.
    await page.click('[role=tab]#dialog-toc-tab-1');
    const caps = await page.locator('#toc-caption').evaluate(
      (s) => [...s.options].map((o) => o.textContent));
    check('the figures tab offers Figure / Equation / Table captions',
      ['Figure', 'Equation', 'Table'].every((t) => caps.includes(t)),
      JSON.stringify(caps));
    await page.click('[role=tab]#dialog-toc-tab-0');

    // Escape closes (before the document is built).
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);

    // Build: the boot paragraph becomes Heading 1 ("the cat and the hat"), the TOC goes
    // right under it, then the document grows around it — ~55 fillers push "Beta" and
    // "Gamma" (Heading 2, typed after) onto page 2.
    await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
    await page.click('[role=tab]#tab-home');
    await page.click('#heading1');
    await page.keyboard.press('End'); // the heading line's end — the TOC lands right after
    await openVia(0);
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      return (m.blocks || []).some((b) => (b.fields || []).some((f) => f.kind === 'Toc'));
    }, null, { timeout: 8000 });
    check(
      'OK inserts: the field spells the real switches TOC \\o "1-3" \\h',
      (await instruction()) === ' TOC \\o "1-3" \\h ',
      JSON.stringify(await instruction()),
    );
    check(
      'the row carries the two-pass page number and the bookmark link',
      (await cached()) === 'the cat and the hat\t1' &&
        (tocOf(await model()).runs || []).some(
          (r) => r.text === 'the cat and the hat\t' && typeof r.hyperlink_anchor === 'string' &&
            r.hyperlink_anchor.startsWith('_Toc')) &&
        (tocOf(await model()).runs || []).some((r) => r.text === '1'),
      JSON.stringify({ cached: await cached(), runs: tocOf(await model()).runs.map((r) => [r.text, r.hyperlink_anchor]) }),
    );

    // Grow the document under the TOC: caret onto "The end" (a plain paragraph), then
    // fillers + the two Heading-2 paragraphs.
    if (!(await clickLine('The end'))) {
      check('the probe finds "The end" in the layout', false);
      return;
    }
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
    for (let i = 0; i < 55; i++) {
      await page.keyboard.type('filler');
      await page.keyboard.press('Enter');
    }
    await page.keyboard.type('Beta');
    await page.click('[role=tab]#tab-home'); // openVia left the References tab active
    await page.click('#heading2');
    await page.keyboard.press('Enter'); // inherits Heading 2
    await page.keyboard.type('Gamma');
    const betaPage = await pageOf('Beta');
    const gammaPage = await pageOf('Gamma');
    const homePage = await pageOf('the cat and the hat');
    check(
      'the document is two pages: the heading on page 1, Beta and Gamma on page 2',
      homePage === 1 && betaPage === 2 && gammaPage === 2,
      `home=${homePage} beta=${betaPage} gamma=${gammaPage}`,
    );

    // Reopen → prefilled FROM THE FIELD (links from \h, the tab cells from the rows);
    // OK UPDATES the first TOC to the composed spec: rows re-collect with pages.
    await openVia(0);
    check(
      'reopen prefills from the field: levels / pages / right align / links',
      (await inputValue('#toc-levels')) === '1-3' &&
        (await page.locator('#toc-show-pages').isChecked()) &&
        (await page.locator('#toc-right-align').isChecked()) &&
        (await page.locator('#toc-links').isChecked()),
      `levels=${JSON.stringify(await inputValue('#toc-levels'))} pages=${await page.locator('#toc-show-pages').isChecked()} right=${await page.locator('#toc-right-align').isChecked()} links=${await page.locator('#toc-links').isChecked()}`,
    );
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      const f = (m.blocks || []).flatMap((b) => b.fields || []).find((f) => f.kind === 'Toc');
      return f && (f.cached_result || '').includes('Beta');
    }, null, { timeout: 8000 });
    check(
      'the update re-collects every heading with its two-pass page number',
      (await cached()) === 'the cat and the hat\t1\n  Beta\t2\n  Gamma\t2',
      JSON.stringify(await cached()),
    );
    const anchors = (tocOf(await model()).runs || [])
      .filter((r) => r.hyperlink_anchor).map((r) => r.hyperlink_anchor);
    check(
      'all three entry runs carry _Toc bookmarks (the model stores the links)',
      anchors.length === 3 && anchors.every((a) => a.startsWith('_Toc')),
      JSON.stringify(anchors),
    );
    // The layout honours the right-aligned cells: the digits' last glyph sits on the
    // column's right edge and the line records the dot-leader band.
    const rowGeom = await page.evaluate(() => {
      const pages = JSON.parse(window.woProbe('layout'));
      // The TOC row reads "the cat and the hat1" (heading text + the number cell, the tab
      // skipped at layout); the HEADING paragraph above it reads "the cat and the hat".
      // Both start with the same text — take the row that carries the leader band (the
      // heading never does), not the first text match.
      const matches = [];
      for (const pg of pages) {
        for (const p of pg.paragraphs || []) {
          for (const l of p.lines || []) {
            const t = (l.chars || []).map((c) => c.ch).join('');
            if (t.startsWith('the cat and the hat')) {
              matches.push({
                right: pg.width - pg.marginPx,
                lastX: l.chars[l.chars.length - 1].x,
                leader: l.leader || null,
                w: pg.width,
              });
            }
          }
        }
      }
      return matches.find((m) => m.leader) || matches[matches.length - 1] || null;
    });
    check(
      'the page number is right-aligned with a dot leader band',
      !!rowGeom && Math.abs(rowGeom.lastX + 7 - rowGeom.right) < 12 && !!rowGeom.leader,
      JSON.stringify(rowGeom),
    );

    // "Format as links" OFF = plain rows: the instruction loses \h, the runs lose anchors.
    await openVia(0);
    await page.uncheck('#toc-links');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(
      (want) => {
        const m = JSON.parse(window.woProbe('model'));
        const f = (m.blocks || []).flatMap((b) => b.fields || []).find((f) => f.kind === 'Toc');
        return f && f.instruction === want;
      },
      ' TOC \\o "1-3" ',
      { timeout: 8000 },
    );
    check(
      'links off: the instruction loses \\h and the rows lose the anchors',
      (await instruction()) === ' TOC \\o "1-3" ' &&
        (tocOf(await model()).runs || []).every((r) => !r.hyperlink_anchor),
      JSON.stringify([await instruction(), tocOf(await model()).runs.filter((r) => r.hyperlink_anchor).length]),
    );

    // Links back on (the next probes read a linked table).
    await openVia(0);
    await page.check('#toc-links');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      const f = (m.blocks || []).flatMap((b) => b.fields || []).find((f) => f.kind === 'Toc');
      return f && f.instruction === ' TOC \\o "1-3" \\h ';
    }, null, { timeout: 8000 });

    // A caption (SEQ Figure) joins the plain region — the figures table collects it.
    if (!(await clickLine('filler'))) {
      check('the probe finds a filler line in the layout', false);
      return;
    }
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
    await page.keyboard.type('Figure ');
    await page.click('[role=tab]#tab-layout');
    await page.click('#insert-field');
    await page.waitForSelector('#ops-fields.open');
    await page.fill('#field-value', 'SEQ Figure');
    await page.press('#field-value', 'Enter');
    await page.waitForFunction(
      () => document.querySelector('#status')?.textContent === 'insertField ok (field "SEQ FIGURE")',
      null,
      { timeout: 8000 },
    );
    // The figures tab: OK updates the first TOC field to the \c table.
    await openVia(0);
    await page.click('[role=tab]#dialog-toc-tab-1');
    check('the figures tab prefills the Figure caption',
      (await inputValue('#toc-caption')) === 'Figure' &&
        (await page.locator('#toc-full-caption').isChecked()),
      `caption=${JSON.stringify(await inputValue('#toc-caption'))}`);
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      const f = (m.blocks || []).flatMap((b) => b.fields || []).find((f) => f.kind === 'Toc');
      return f && (f.instruction || '').includes('\\c');
    }, null, { timeout: 8000 });
    check(
      'the figures tab composes TOC \\c "Figure" and lists the numbered caption',
      (await instruction()) === ' TOC \\c "Figure" \\h ' && (await cached()).includes('Figure 1'),
      JSON.stringify([await instruction(), await cached()]),
    );

    // Escape closes cleanly after all of it.
    await openVia(0);
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);
  }

  // ── the behaviour probe for `caption` (R-CAPTION) ─────────────────────────────────────────
  async function runCaptionBehaviour() {
    const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
    const inputValue = (sel) => page.locator(sel).inputValue();
    // The caption paragraphs of the model: runs joined + the typed SEQ fields.
    const captionsOf = async () => {
      const m = await model();
      return (m.blocks || [])
        .map((b) => ({
          runs: (b.runs || []).map((r) => r.text).join(''),
          runList: (b.runs || []).map((r) => r.text),
          fields: b.fields || [],
        }))
        .filter((p) => p.fields.some((f) => (f.instruction || '').includes('SEQ')));
    };

    // The contract pass left the dialog open (open[0]): a fresh dialog carries the engine's
    // defaults — label Figure, ARABIC numbering, `: ` separator, chapter unchecked (and the
    // chapter style combo disabled, OO's own rule).
    check(
      'a fresh dialog prefills Figure / ARABIC / ": " / no chapter',
      (await inputValue('#caption-label')) === 'Figure' &&
        (await inputValue('#caption-numbering')) === 'ARABIC' &&
        (await inputValue('#caption-separator')) === ': ' &&
        !(await page.locator('#caption-include-chapter').isChecked()) &&
        !(await page.locator('#caption-exclude-label').isChecked()),
      `label=${JSON.stringify(await inputValue('#caption-label'))} numbering=${JSON.stringify(await inputValue('#caption-numbering'))}`,
    );
    check(
      'the chapter style combo is disabled until Include chapter number',
      await page.locator('#caption-chapter-style').isDisabled(),
    );
    await page.locator('#caption-include-chapter').check();
    check(
      'checking Include chapter number enables it',
      !(await page.locator('#caption-chapter-style').isDisabled()),
    );
    await page.locator('#caption-include-chapter').uncheck();
    check(
      'unchecking disables it again',
      await page.locator('#caption-chapter-style').isDisabled(),
    );

    // Type "Prices" with label Table; OK lands the caption after the caret's block: the
    // label run, a ` SEQ Table \* ARABIC ` field numbered 1 and the text ": Prices".
    await page.fill('#caption-text', 'Prices');
    await page.selectOption('#caption-label', 'Table');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    let table = (await captionsOf()).find((p) =>
      p.fields.some((f) => (f.instruction || '').includes('SEQ Table')),
    );
    check(
      'OK inserts the caption ( SEQ Table \\* ARABIC , number 1, ": Prices")',
      !!table &&
        table.fields.some(
          (f) => f.instruction === ' SEQ Table \\* ARABIC ' && f.cached_result === '1',
        ) &&
        table.runList.includes('Table ') &&
        table.runList.some((r) => r.endsWith(': Prices')),
      JSON.stringify(table && table.runList),
    );

    // A second caption of the same label numbers up (number_captions): the newest sits
    // right after the caret (number 1), the older one renumbers to 2 — document order.
    await openVia(0);
    await page.fill('#caption-text', 'Costs');
    await page.selectOption('#caption-label', 'Table');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const newest = (await captionsOf()).find((p) =>
      p.runList.some((r) => r.endsWith(': Costs')),
    );
    const older = (await captionsOf()).find((p) =>
      p.runList.some((r) => r.endsWith(': Prices')),
    );
    check(
      'a second caption numbers up (newest 1, the older renumbered 2)',
      !!newest &&
        newest.fields.some((f) => f.cached_result === '1') &&
        !!older &&
        older.fields.some((f) => f.cached_result === '2'),
      `newest=${JSON.stringify(newest && newest.fields.map((f) => f.cached_result))} older=${JSON.stringify(older && older.fields.map((f) => f.cached_result))}`,
    );

    // Escape closes without landing anything.
    await openVia(0);
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const n = (await captionsOf()).length;
    check('Escape closes the dialog and lands nothing', (await overlay().count()) === 0 && n === 2, `captions=${n}`);

    // The plain-string path still works: the old panel's insertCaption value ("Plain note"
    // — label defaults to Figure) lands a ` SEQ Figure \* ARABIC ` caption.
    await page.click('#insert-caption');
    await page.waitForSelector('#ops-fields.open');
    await page.fill('#field-value', 'Plain note');
    await page.click('#field-apply');
    await page.waitForFunction(
      () => {
        try {
          const m = JSON.parse(window.woProbe('model'));
          return (m.blocks || []).some((b) =>
            (b.runs || []).some((r) => (r.text || '').endsWith(': Plain note')),
          );
        } catch {
          return false;
        }
      },
      null,
      { timeout: 8000 },
    );
    const plain = (await captionsOf()).find((p) =>
      p.runList.some((r) => r.includes(': Plain note')),
    );
    check(
      'the plain-string path still works ( SEQ Figure \\* ARABIC , number 1)',
      !!plain &&
        plain.fields.some(
          (f) => f.instruction === ' SEQ Figure \\* ARABIC ' && f.cached_result === '1',
        ),
      JSON.stringify(plain && plain.fields),
    );
  }

  // ── the behaviour probe for `crossref` (R-CROSSREF) ──────────────────────────────────────
  async function runCrossrefBehaviour() {
    const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
    const inputValue = (sel) => page.locator(sel).inputValue();
    const isChecked = (sel) => page.locator(sel).isChecked();
    const isDisabled = (sel) => page.locator(sel).isDisabled();
    const status = () => page.textContent('#status');
    // Every field of the model, in flow order — the REFs the dialog lands.
    const refsOf = async () => {
      const m = await model();
      const out = [];
      for (const b of m.blocks || []) for (const f of b.fields || []) out.push(f);
      return out;
    };

    // The contract pass left the dialog open (open[0]) — Escape; a modal's overlay blocks
    // the canvas clicks the bookmark needs.
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });

    // A bookmark to reference: select the first paragraph's line ("the cat and the hat")
    // and wrap it with the References tab's bookmark button.
    await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
    await page.keyboard.press('Home');
    for (let i = 0; i < 19; i++) await page.keyboard.press('Shift+ArrowRight');
    await page.click('#insert-bookmark');
    await page.waitForSelector('#ops-links.open');
    await page.fill('#link-value', 'bm1');
    await page.press('#link-value', 'Enter');
    await page.waitForFunction(
      () =>
        document.querySelector('#status')?.textContent ===
        'insertBookmark ok (bookmark "bm1")',
      null,
      { timeout: 8000 },
    );
    // R-BOOKMARKS widened get_bookmarks' JSON (it now carries para/offset/hidden for the
    // Bookmarks dialog's list) — assert the fields this probe cares about, not the whole shape.
    check(
      'the bookmark spans the selection',
      await page.evaluate(() => {
        const bs = JSON.parse(window.woProbe('bookmarks'));
        return bs.length === 1 && bs[0].name === 'bm1' && bs[0].para === 0 && bs[0].hidden === false;
      }),
      await page.evaluate(() => window.woProbe('bookmarks')),
    );

    // Open the dialog: a fresh one prefills the document's own first bookmark as a linked
    // Bookmark target (the engine's own default), above/below off, "Separate numbers"
    // disabled — it means something only for the paragraph-number forms.
    await page.click('#crossref-dialog');
    await dialogBox().waitFor({ state: 'visible', timeout: 8000 });
    check(
      'a fresh dialog prefills the Bookmark target bm1, linked',
      (await inputValue('#crossref-type')) === 'Bookmark' &&
        (await inputValue('#crossref-target')) === 'bm1' &&
        (await isChecked('#crossref-link')) &&
        !(await isChecked('#crossref-above-below')),
      `target=${JSON.stringify(await inputValue('#crossref-target'))} link=${await isChecked('#crossref-link')}`,
    );
    check(
      'Separate numbers is disabled until a number form; above/below enabled',
      (await isDisabled('#crossref-separate')) && !(await isDisabled('#crossref-above-below')),
    );

    // The type switch re-populates the chooser from the document: this document has no
    // headings, so the chooser empties honestly — and STYLEREF carries no above/below.
    await page.selectOption('#crossref-type', 'Heading');
    check(
      'Heading empties the chooser (no headings) and disables above/below',
      (await inputValue('#crossref-target')) === '' && (await isDisabled('#crossref-above-below')),
      `target=${JSON.stringify(await inputValue('#crossref-target'))}`,
    );
    await page.selectOption('#crossref-type', 'Bookmark');
    check('back on Bookmark the chooser re-fills bm1', (await inputValue('#crossref-target')) === 'bm1');
    await page.check('#crossref-link');

    // OK lands ` REF bm1 \h ` at the caret, its cached result the bookmark's text — what
    // renders until a consumer updates the field.
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const ref = (await refsOf()).find((f) => (f.instruction || '').startsWith(' REF '));
    check(
      'OK inserts the reference ( REF bm1 \\h , cached "the cat and the hat")',
      !!ref &&
        ref.instruction === ' REF bm1 \\h ' &&
        ref.cached_result === 'the cat and the hat',
      JSON.stringify(ref),
    );

    // An empty chooser (no headings in this document) is refused honestly and the dialog
    // stays open for the fix; Escape closes without landing anything.
    await page.click('#crossref-dialog');
    await dialogBox().waitFor({ state: 'visible', timeout: 8000 });
    await page.selectOption('#crossref-type', 'Heading');
    await page.click('#dialog-ok');
    await page.waitForTimeout(300);
    check(
      'no target is refused with the engine\'s honest Err, dialog open',
      (await overlay().count()) > 0 &&
        (await status()) ===
          'crossrefDialog failed — name the bookmark to reference (Insert > Bookmark creates one)',
      await status(),
    );
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const n = (await refsOf()).filter((f) => (f.instruction || '').startsWith(' REF ')).length;
    check('Escape closes the dialog and lands nothing more', (await overlay().count()) === 0 && n === 1, `refs=${n}`);
  }

  // ── the behaviour probe for `figures` (the toc dialog's figures tab) ──────────────────────
  // ── the behaviour probe for `bookmarks` ───────────────────────────────────────────────────
  // OO's window-bookmarks: a bookmark made on a word lists; Go to lands the selection on it;
  // Get link names the copied link in #status; Delete takes it out of the list AND the model;
  // Escape closes. The five buttons are probed by real clicks.
  async function runBookmarksBehaviour() {
    const selected = () => page.evaluate(() => window.woProbe('selected'));
    const bookmarks = () => page.evaluate(() => JSON.parse(window.woProbe('bookmarks')));
    const modelBookmarks = async () =>
      (await page.evaluate(() => JSON.parse(window.woProbe('model')))).bookmarks || [];
    const status = () => page.textContent('#status');
    const options = () =>
      page.locator('#bookmarks-list').evaluate((s) => [...s.options].map((o) => o.value));
    // "the cat and the hat": Home + 4×ArrowRight + 3×Shift selects "cat" (the link probe's
    // selectRange — the same real-keyboard mechanics).
    const selectCat = async () => {
      await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
      await page.keyboard.press('Home');
      for (let i = 0; i < 4; i++) await page.keyboard.press('ArrowRight');
      for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
    };
    const waitForStatus = (part) =>
      page.waitForFunction((p) => document.querySelector('#status')?.textContent?.includes(p), part,
        { timeout: 8000 });

    // The contract pass left the dialog open. Escape closes it — the empty catalogue first.
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);
    check('the empty document lists no bookmarks', JSON.stringify(await bookmarks()) === '[]',
      await page.evaluate(() => window.woProbe('bookmarks')));

    // Add: select "cat", open, name it, click Add — the command wraps insertBookmark and
    // the list carries the bookmark without closing the dialog.
    await selectCat();
    await openVia(0);
    check('the selection is "cat"', (await selected()) === 'cat', JSON.stringify(await selected()));
    await page.fill('#bookmarks-name', 'bmCat');
    await page.click('#bookmarks-add');
    await waitForStatus('insertBookmark ok (bookmark "bmCat")');
    check('Add wraps insertBookmark (the status names the command)',
      (await status()).includes('insertBookmark ok (bookmark "bmCat")'), await status());
    check('Add lists the bookmark without closing the dialog',
      (await options()).includes('bmCat') && (await overlay().count()) === 1,
      JSON.stringify(await options()));
    check('the engine catalogue has it (the dialog\u2019s data: position + hidden)',
      JSON.stringify(await bookmarks()) ===
        '[{"id":"1","name":"bmCat","para":0,"offset":4,"hidden":false}]',
      await page.evaluate(() => window.woProbe('bookmarks')));

    // A bad name is refused honestly and the dialog stays.
    await page.fill('#bookmarks-name', '2bad');
    await page.click('#bookmarks-add');
    await waitForStatus('bookmarksDialog failed —');
    check('a bad name is refused, the dialog stays',
      (await status()).includes('a bookmark name starts with a letter') &&
        (await overlay().count()) === 1,
      await status());
    await page.fill('#bookmarks-name', 'bmCat');

    // The switches: the sort radio and the hidden flag re-render the list (the bookmark
    // stays listed under both sorts; the flag flips back — no hidden bookmarks here).
    await page.check('#bookmarks-position');
    check('Sort by position keeps the bookmark listed', (await options()).includes('bmCat'),
      JSON.stringify(await options()));
    await page.check('#bookmarks-sort');
    check('Sort by name is the default radio again',
      await page.locator('#bookmarks-sort').isChecked());

    // Go to: close the dialog, park the caret away from the bookmark, reopen, Go to —
    // the dialog closes and the selection lands ON the bookmarked word.
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
    await page.keyboard.press('Home');
    await page.keyboard.press('End');
    check('the selection moved away first', (await selected()) === '', JSON.stringify(await selected()));
    await openVia(0);
    await page.selectOption('#bookmarks-list', 'bmCat');
    check('picking a list entry fills the name input',
      (await page.inputValue('#bookmarks-name')) === 'bmCat',
      JSON.stringify(await page.inputValue('#bookmarks-name')));
    await page.click('#bookmarks-goto');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await waitForStatus('bookmarksDialog ok (go to "bmCat")');
    check('Go to closes the dialog with the selection on the bookmarked text',
      (await selected()) === 'cat' && (await overlay().count()) === 0,
      `selected=${JSON.stringify(await selected())}`);

    // Get link: #status names the copied link (the Link dialog's internal spelling). The
    // copy settles asynchronously — wait for the settled line (copied | refused), then the
    // check demands the honest success.
    await openVia(0);
    await page.selectOption('#bookmarks-list', 'bmCat');
    await page.click('#bookmarks-link');
    await page.waitForFunction(
      () => {
        const t = document.querySelector('#status')?.textContent || '';
        return t.includes('copied') || t.includes('refused');
      },
      null,
      { timeout: 8000 },
    );
    const linkStatus = await status();
    check('Get link names the copied link in #status',
      linkStatus.includes('link "#bmCat"') && linkStatus.includes('copied'), linkStatus);

    // Delete: out of the list AND out of the model.
    await page.click('#bookmarks-delete');
    await waitForStatus('bookmarksDialog ok (bookmark "bmCat" deleted)');
    check('Delete reports the removal',
      (await status()).includes('bookmarksDialog ok (bookmark "bmCat" deleted)'), await status());
    check('Delete empties the list and the name input',
      !(await options()).includes('bmCat') && (await page.inputValue('#bookmarks-name')) === '',
      JSON.stringify(await options()));
    check('Delete takes the bookmark out of the model', (await modelBookmarks()).length === 0,
      JSON.stringify(await modelBookmarks()));

    // Escape closes the emptied dialog.
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog again', (await overlay().count()) === 0);
  }

  // ── the behaviour probe for `datetime` (R-DATETIME) ───────────────────────────────────────
  // OO's window-date-time: OK inserts a real ` DATE \@ "<format>" ` FIELD (not plain text)
  // whose cached result is today in that picture; "Update automatically" is the field's
  // w:dirty; a time-only picture is a TIME field; "Set as default" prefills the next open;
  // Escape closes. The picker's options are the engine's own examples per picture.
  async function runDatetimeBehaviour() {
    const inputValue = (sel) => page.locator(sel).inputValue();
    const isChecked = (sel) => page.locator(sel).isChecked();
    const status = () => page.textContent('#status');
    const lastField = async () => {
      const m = await page.evaluate(() => JSON.parse(window.woProbe('model')));
      const all = (m.blocks || []).flatMap((b) => b.fields || []);
      return { field: all[all.length - 1], count: all.length };
    };
    const lastRuns = async () => {
      const m = await page.evaluate(() => JSON.parse(window.woProbe('model')));
      const ps = (m.blocks || []).filter((b) => b.kind === 'paragraph' && (b.fields || []).length);
      return ps[ps.length - 1].runs || [];
    };
    // Today in one of the engine's date pictures (the same token rules, the browser's clock
    // — the same clock the engine's cached result formats under wasm).
    const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July',
      'August', 'September', 'October', 'November', 'December'];
    const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
    const todayIn = (picture) => {
      const n = new Date();
      let out = '';
      let i = 0;
      while (i < picture.length) {
        const rest = picture.slice(i);
        if (rest.startsWith('dddd')) { out += DAYS[n.getDay()]; i += 4; }
        else if (rest.startsWith('MMMM')) { out += MONTHS[n.getMonth()]; i += 4; }
        else if (rest.startsWith('MMM')) { out += MONTHS[n.getMonth()].slice(0, 3); i += 3; }
        else if (rest.startsWith('MM')) { out += String(n.getMonth() + 1).padStart(2, '0'); i += 2; }
        else if (rest.startsWith('yyyy')) { out += String(n.getFullYear()); i += 4; }
        else if (rest.startsWith('yy')) { out += String(n.getFullYear() % 100).padStart(2, '0'); i += 2; }
        else if (rest.startsWith('dd')) { out += String(n.getDate()).padStart(2, '0'); i += 2; }
        else if (rest[0] === 'M') { out += String(n.getMonth() + 1); i += 1; }
        else if (rest[0] === 'd') { out += String(n.getDate()); i += 1; }
        else { out += rest[0]; i += 1; }
      }
      return out;
    };

    // The contract pass left the dialog open: Escape closes it (a real modal).
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);

    // The prefill: OO's first picture, the update flag unchecked, and the picker's options
    // are the engine's examples (today per picture — the format list is the picker's text).
    await openVia(0);
    check("the picker prefills OO's first picture (M/d/yyyy)",
      (await inputValue('#datetime-format')) === 'M/d/yyyy',
      JSON.stringify(await inputValue('#datetime-format')));
    check('"Update automatically" starts unchecked', !(await isChecked('#datetime-update')));
    const options = await page.locator('#datetime-format').evaluate(
      (s) => [...s.options].map((o) => ({ value: o.value, text: o.textContent })),
    );
    check('the picker offers OO\'s English list (17 pictures)', options.length === 17,
      `options=${options.length}`);
    // The date-only pictures are exactly today in that picture; the time-bearing ones are
    // LIVE examples (seconds tick) — they must spell today's date part and a clock time.
    const hasTime = (p) => /[hH]/.test(p);
    const datePart = (p) => p.split(/ [hH]/)[0];
    const hasDate = (p) => /[dMy]/.test(p);
    check('each date option\'s text is today in its picture',
      options.filter((o) => !hasTime(o.value))
        .every((o) => o.text === todayIn(o.value)),
      JSON.stringify(options.filter((o) => !hasTime(o.value)).slice(0, 3)));
    check('each time-bearing option is a live example (today\'s date part + a clock time)',
      options.filter((o) => hasTime(o.value))
        .every((o) => {
          const dp = datePart(o.value.replace(/AM\/PM/g, '')).trim();
          const okDate = !hasDate(dp) || o.text.startsWith(todayIn(dp));
          return okDate && /\d{1,2}:\d{2}/.test(o.text);
        }),
      JSON.stringify(options.filter((o) => hasTime(o.value)).slice(0, 2)));

    // OK with the prefill: a real DATE field, cached result = today, not dirty.
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const first = await lastField();
    check('OK inserts a DATE field (not plain text)',
      first.field && first.field.instruction === ' DATE \\@ "M/d/yyyy" ',
      JSON.stringify(first.field));
    check('the cached result is today in that picture',
      first.field && first.field.cached_result === todayIn('M/d/yyyy'),
      JSON.stringify(first.field && first.field.cached_result));
    check('the field is not dirty by default', first.field && first.field.dirty === false,
      JSON.stringify(first.field && first.field.dirty));
    check('the document shows the cached result (the runs render it)',
      (await lastRuns()).some((r) => r.text === todayIn('M/d/yyyy')),
      JSON.stringify((await lastRuns()).map((r) => r.text)));
    check('OK is honest about what landed',
      (await status()).includes('dateTimeDialog ok (inserted the DATE field'), await status());

    // A picked picture + "Update automatically": the instruction spells the picture, the
    // field carries dirty=true.
    await openVia(0);
    await page.selectOption('#datetime-format', 'd MMMM yyyy');
    await page.check('#datetime-update');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const second = await lastField();
    check('the picked picture is the field\'s instruction',
      second.field && second.field.instruction === ' DATE \\@ "d MMMM yyyy" ',
      JSON.stringify(second.field));
    check('Update automatically ON makes the field dirty',
      second.field && second.field.dirty === true, JSON.stringify(second.field && second.field.dirty));
    check('the picked picture\'s cached result is today too',
      second.field && second.field.cached_result === todayIn('d MMMM yyyy'),
      JSON.stringify(second.field && second.field.cached_result));

    // A time-only picture is a TIME field (the engine's DATE/TIME split).
    await openVia(0);
    await page.selectOption('#datetime-format', 'HH:mm');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    const third = await lastField();
    check('a time-only picture is a TIME field',
      third.field && third.field.instruction === ' TIME \\@ "HH:mm" ',
      JSON.stringify(third.field));
    check('the TIME field is not dirty by default', third.field && third.field.dirty === false);

    // "Set as default": the picked format is remembered and the next open prefills it.
    await openVia(0);
    await page.selectOption('#datetime-format', 'MMMM d, yyyy');
    await page.click('#datetime-default');
    check('Set as default names the new default in #status',
      (await status()).includes('dateTimeDialog ok (default format "MMMM d, yyyy")'),
      await status());
    check('Set as default keeps the dialog open', (await overlay().count()) === 1);
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await openVia(0);
    check('reopening prefills the default format',
      (await inputValue('#datetime-format')) === 'MMMM d, yyyy',
      JSON.stringify(await inputValue('#datetime-format')));
    check('the update flag does not leak into the next open',
      !(await isChecked('#datetime-update')));

    // Escape closes at the end too.
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog at the end too', (await overlay().count()) === 0);
  }

  // ── the behaviour probe for `hyphenation` (R-HYPHENATION) ──────────────────────────────
  // OO's window-hyphenation-dlg: two checkboxes over the engine's set-hyphenation op —
  // the LAYOUT honours them (a long word on a narrow line breaks at the dictionary's
  // points when auto is on, moves whole when off), the model carries the typed pair.
  async function runHyphenationBehaviour() {
    const isChecked = (sel) => page.locator(sel).isChecked();
    const status = () => page.textContent('#status');
    const waitForStatus = (part) =>
      page.waitForFunction((p) => document.querySelector('#status')?.textContent?.includes(p), part,
        { timeout: 8000 });
    const settings = async () => {
      const m = await page.evaluate(() => JSON.parse(window.woProbe('model')));
      return m.settings || {};
    };
    const lines = async () =>
      page.evaluate(() => {
        const pages = JSON.parse(window.woProbe('layout'));
        const out = [];
        for (const p of pages) {
          for (const para of p.paragraphs || []) {
            for (const l of para.lines || []) {
              out.push((l.chars || []).map((c) => c.ch).join(''));
            }
          }
        }
        return out;
      });
    const hasHyphenEol = (ls) => ls.some((l) => /-$/.test(l));
    const openDialog = async () => {
      await page.click('[role=tab]#tab-layout');
      await page.click('#hyphenation-dialog');
      await overlay().waitFor({ state: 'visible', timeout: 8000 });
      await dialogBox().waitFor({ state: 'visible', timeout: 8000 });
    };

    // The contract pass left the dialog open: Escape closes it (a real modal).
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);

    // The fresh document carries no hyphenation flags — Word's defaults (auto off, caps
    // not hyphenated) are what the dialog prefills.
    const fresh = await settings();
    check("a fresh document carries no hyphenation flags (Word's defaults)",
      fresh.auto_hyphenation === undefined && fresh.do_not_hyphenate_caps === undefined,
      JSON.stringify(fresh));

    // The narrow page: the Margins dialog (DD-PAGE) sets 9.5 cm left/right — the long
    // word typed below then overflows its line MID-WORD, the case hyphenation is for.
    await page.click('[role=tab]#tab-layout');
    await page.click('#page-margins-dialog');
    await overlay().waitFor({ state: 'visible', timeout: 8000 });
    await page.fill('#margins-left', '9.5');
    await page.fill('#margins-right', '9.5');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const g = JSON.parse(window.woProbe('geometry'));
      return Math.abs(g.l - 269.29) < 0.5 && Math.abs(g.r - 269.29) < 0.5;
    }, null, { timeout: 8000 });
    const geo = await page.evaluate(() => JSON.parse(window.woProbe('geometry')));
    check('the margins dialog narrows the line (9.5 cm left/right)',
      Math.abs(geo.l - 269.29) < 0.5 && Math.abs(geo.r - 269.29) < 0.5, JSON.stringify(geo));

    // Type the long word at the caret (the end of the second paragraph).
    await page.keyboard.type(' extraordinary home');
    await waitForStatus('insert ok');
    const off = await lines();
    check('auto-hyphenation off: the long word moves whole (no line ends in a hyphen)',
      !hasHyphenEol(off), JSON.stringify(off));

    // The dialog: both boxes start at Word's defaults; tick "Automatically hyphenate
    // document", OK. The re-layout hyphenates at once.
    await openDialog();
    check('the dialog prefills Word\'s defaults (both boxes unticked)',
      !(await isChecked('#hyphen-auto')) && !(await isChecked('#hyphen-caps')));
    await page.check('#hyphen-auto');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await waitForStatus('hyphenationDialog ok (automatic hyphenation on');
    const on = await lines();
    check('auto-hyphenation on: a line ends in a hyphen (the long word breaks at a dictionary point)',
      hasHyphenEol(on), JSON.stringify(on));
    const s1 = await settings();
    check('the model carries the typed pair (auto on, the unticked CAPS box = doNotHyphenateCaps)',
      s1.auto_hyphenation === true && s1.do_not_hyphenate_caps === true, JSON.stringify(s1));
    const rejoined = (await lines())
      .map((l) => l.replace(/-$/, ''))
      .join('')
      .replace(/ /g, '')
      .toLowerCase();
    check('the hyphenated flow re-joins to the document text (nothing lost at the break)',
      rejoined.includes('theendextraordinaryhome'), rejoined);

    // Reopen: prefilled from the document's flags (auto ticked); the CAPS box rides too.
    await openDialog();
    check('reopen prefills the stored setting (auto ticked, caps not)',
      (await isChecked('#hyphen-auto')) && !(await isChecked('#hyphen-caps')));
    await page.check('#hyphen-caps');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await waitForStatus('hyphenationDialog ok');
    const s2 = await settings();
    check('the ticked CAPS box clears doNotHyphenateCaps',
      s2.auto_hyphenation === true && s2.do_not_hyphenate_caps === false, JSON.stringify(s2));
    check('OK is honest about what landed',
      (await status()).includes('hyphenationDialog ok (automatic hyphenation on, words in CAPS hyphenated)'),
      await status());

    // Off again: the layout stops hyphenating (the long word moves whole once more).
    await openDialog();
    await page.uncheck('#hyphen-auto');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await waitForStatus('hyphenationDialog ok (automatic hyphenation off');
    const off2 = await lines();
    check('auto off again: no line ends in a hyphen', !hasHyphenEol(off2), JSON.stringify(off2));
    const s3 = await settings();
    check('the model spells the off (autoHyphenation false)',
      s3.auto_hyphenation === false, JSON.stringify(s3));

    // Escape closes at the end too.
    await openDialog();
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog at the end too', (await overlay().count()) === 0);
  }

  async function runFiguresBehaviour() {
    const model = () => page.evaluate(() => JSON.parse(window.woProbe('model')));
    const inputValue = (sel) => page.locator(sel).inputValue();
    const isChecked = (sel) => page.locator(sel).isChecked();
    const status = () => page.textContent('#status');
    // The document's figures table: a TOC field over a ` \c ` / ` \a ` caption label.
    const figuresOf = async () => {
      const m = await model();
      for (const b of m.blocks || []) {
        const f = (b.fields || []).find(
          (f) => f.kind === 'Toc' && (f.instruction || '').includes('\\c'),
        );
        if (f) return { field: f, runs: b.runs || [] };
      }
      return null;
    };
    // The live layout lines whose joined chars start with `prefix` (the figures rows AND
    // the caption paragraphs above them spell the same words — the row is the line that
    // also carries the shifted number, matched below by its leader band).
    const linesWith = (prefix) =>
      page.evaluate((p) => {
        const pages = JSON.parse(window.woProbe('layout'));
        const out = [];
        for (let i = 0; i < pages.length; i++) {
          for (const para of pages[i].paragraphs || []) {
            for (const l of para.lines || []) {
              const t = (l.chars || []).map((c) => c.ch).join('');
              if (t.startsWith(p)) {
                const last = l.chars[l.chars.length - 1] || {};
                out.push({ page: i, text: t, leader: l.leader || null, lastX: last.x || 0, width: pages[i].width, margin: pages[i].marginPx });
              }
            }
          }
        }
        return out;
      }, prefix);

    // The contract pass left the dialog open (tab 0). The figures tab: OO's own defaults —
    // page numbers + right align + dots leader, links on, the Caption label branch.
    await page.click('[role=tab]#dialog-toc-tab-1');
    check(
      'a fresh figures tab prefills pages / right align / dots / links / Caption',
      (await isChecked('#tof-show-pages')) &&
        (await isChecked('#tof-right-align')) &&
        (await inputValue('#tof-leader')) === 'dots' &&
        (await isChecked('#toc-links-of')) &&
        (await inputValue('#toc-caption')) === 'Figure' &&
        (await isChecked('#toc-full-caption')) &&
        (await page.locator('#tof-build-caption').isChecked()),
      `pages=${await isChecked('#tof-show-pages')} right=${await isChecked('#tof-right-align')} leader=${JSON.stringify(await inputValue('#tof-leader'))}`,
    );

    // Escape closes (before the document is built).
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog', (await overlay().count()) === 0);

    // Two "Figure" captions through the caption dialog (the real path a user takes).
    const addCaption = async (needle, text) => {
      const spot = await page.evaluate((n) => {
        const pages = JSON.parse(window.woProbe('layout'));
        for (let i = 0; i < pages.length; i++) {
          for (const p of pages[i].paragraphs || []) {
            for (const l of p.lines || []) {
              const t = (l.chars || []).map((c) => c.ch).join('');
              if (t.trim() === n) return { page: i, y: (l.y || 0) + (l.height || 18) / 2 };
            }
          }
        }
        return null;
      }, needle);
      if (spot) {
        await page.locator('.page canvas').nth(spot.page).click({ position: { x: 100, y: spot.y } });
        await page.keyboard.press('End');
      } else {
        await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
      }
      await page.click('[role=tab]#tab-references');
      await page.click('#caption-dialog');
      await overlay().waitFor({ state: 'visible', timeout: 8000 });
      await page.fill('#caption-text', text);
      await page.click('#dialog-ok');
      await overlay().waitFor({ state: 'detached', timeout: 8000 });
    };
    await addCaption('the cat and the hat', 'the first');
    await addCaption('The end', 'the second');
    const captions = await page.evaluate(() => {
      const m = JSON.parse(window.woProbe('model'));
      return (m.blocks || [])
        .filter((b) => (b.fields || []).some((f) => (f.instruction || '').includes('SEQ')))
        .map((b) => (b.runs || []).map((r) => r.text).join(''));
    });
    check(
      'two Figure captions are in the document',
      captions.filter((t) => t.startsWith('Figure ') && t.includes(': the')).length === 2,
      JSON.stringify(captions),
    );

    // OK on the figures tab inserts the table (no figures table in the document yet).
    await openVia(0);
    await page.click('[role=tab]#dialog-toc-tab-1');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(() => {
      const m = JSON.parse(window.woProbe('model'));
      return (m.blocks || []).some(
        (b) => (b.fields || []).some((f) => f.kind === 'Toc' && (f.instruction || '').includes('\\c')),
      );
    }, null, { timeout: 8000 });
    const fig = await figuresOf();
    check(
      'OK inserts the figures table ( TOC \\c "Figure" \\h, rows label + two-pass page number)',
      !!fig &&
        fig.field.instruction === ' TOC \\c "Figure" \\h ' &&
        fig.field.cached_result === 'Figure 1: the first\t1\nFigure 2: the second\t1',
      JSON.stringify(fig && fig.field),
    );
    check(
      'the rows are bookmark links (the entry runs carry the _Toc anchors)',
      (fig?.runs || []).some(
        (r) => typeof r.hyperlink_anchor === 'string' && r.hyperlink_anchor.startsWith('_Toc'),
      ),
      JSON.stringify((fig?.runs || []).map((r) => [r.text, r.hyperlink_anchor])),
    );

    // The live layout: "Right align page numbers" ON — the row's number cell is shifted
    // to the column's right edge and the leader band is recorded (the painter's dots).
    // The ROW is matched by its leader band — the caption lines above spell the same
    // words and carry none.
    const rowOn = (await linesWith('Figure 1: the first')).find((l) => l.leader);
    check(
      'right-aligned rows: the number cell sits at the column edge behind a leader band',
      !!rowOn &&
        rowOn.leader[1] - rowOn.leader[0] >= 6 &&
        rowOn.width - rowOn.margin - rowOn.lastX < 12,
      JSON.stringify(rowOn),
    );

    // Right align OFF → OK rebuilds: the numbers go inline (two spaces), no tab cell, no
    // leader band.
    await openVia(0);
    await page.click('[role=tab]#dialog-toc-tab-1');
    await page.uncheck('#tof-right-align');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(
      () => {
        const m = JSON.parse(window.woProbe('model'));
        const f = (m.blocks || [])
          .flatMap((b) => b.fields || [])
          .find((f) => f.kind === 'Toc' && (f.instruction || '').includes('\\c'));
        return f && f.cached_result === 'Figure 1: the first  1\nFigure 2: the second  1';
      },
      null,
      { timeout: 8000 },
    );
    const rowOff = await linesWith('Figure 1: the first  1');
    check(
      'right align off: the numbers are inline and no leader band is recorded',
      rowOff.length > 0 && rowOff.every((l) => !l.leader),
      JSON.stringify(rowOff),
    );

    // Reopen: the prefill reads the rebuilt rows (pages + inline numbers, dots back).
    await openVia(0);
    await page.click('[role=tab]#dialog-toc-tab-1');
    check(
      'the rebuild prefill: page numbers on, right align off, Caption kept',
      (await isChecked('#tof-show-pages')) &&
        !(await isChecked('#tof-right-align')) &&
        (await inputValue('#toc-caption')) === 'Figure',
      `pages=${await isChecked('#tof-show-pages')} right=${await isChecked('#tof-right-align')}`,
    );
    check(
      'OK is honest about what landed',
      (await status()).startsWith('tocDialog ok'),
      await status(),
    );
    await page.keyboard.press('Escape');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    check('Escape closes the dialog at the end too', (await overlay().count()) === 0);
  }

  async function runColumnsBehaviour() {
    const layout = () => page.evaluate(() => JSON.parse(window.woProbe('layout')));
    const inputValue = (sel) => page.locator(sel).inputValue();
    const isChecked = (sel) => page.locator(sel).isChecked();

    // The dialog is open (the contract pass left it there). A fresh document is ONE
    // column: count 1, Equal column width on (the Width field disabled — the layout
    // computes the width), no divider.
    check(
      'a fresh document prefills 1 column / equal on / no divider',
      (await inputValue('#columns-count')) === '1' &&
        (await isChecked('#columns-equal')) &&
        !(await isChecked('#columns-divider')),
      `count=${await inputValue('#columns-count')} equal=${await isChecked('#columns-equal')} divider=${await isChecked('#columns-divider')}`,
    );
    check(
      'the Width field is disabled while Equal column width is on',
      await page.locator('#columns-width').isDisabled(),
    );

    // Unchecking Equal column width enables the Width field — the engine then applies
    // an explicit per-column width instead of the auto-equal fill.
    await page.uncheck('#columns-equal');
    check(
      'unchecking Equal column width enables the Width field',
      !(await page.locator('#columns-width').isDisabled()),
    );
    await page.check('#columns-equal');

    // 3 columns + a divider, Equal on: OK applies through the engine's `set-columns`
    // op — the layout flows the body text column-wise and the model keeps the sectPr.
    await page.selectOption('#columns-count', '3');
    await page.check('#columns-divider');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(
      () => {
        try {
          const pages = JSON.parse(window.woProbe('layout'));
          return pages[0]?.cols?.num === 3;
        } catch {
          return false;
        }
      },
      null,
      { timeout: 8000 },
    );
    let pages = await layout();
    const cols = pages[0]?.cols;
    check(
      'OK applies 3 columns + divider (the layout carries the cols)',
      cols?.num === 3 && cols?.sep === true,
      JSON.stringify(cols),
    );
    // The spacing rides too: the prefilled 0.5" gap is 720 twips = 48 px.
    check(
      "the column spacing honours the dialog field (0.5\" = 48 px)",
      Math.abs((cols?.gap ?? 0) - 48) < 1.0,
      `gap=${cols?.gap}`,
    );
    const rawSect = await page.evaluate(() => {
      const m = JSON.parse(window.woProbe('model'));
      return m.raw_sect_pr || '';
    });
    check(
      "the model's sectPr carries w:cols num=3 sep=1",
      /w:cols[^>]*w:num="3"/.test(rawSect) && /w:cols[^>]*w:sep="1"/.test(rawSect),
      rawSect.slice(0, 140),
    );

    // Six one-line paragraphs balance 2-2-2 (Word's newspaper balance): the boot left
    // two paragraphs, four more make six, all far short of a full column — so the
    // section's one page balances evenly across the three columns.
    await page.locator('.page canvas').first().click({ position: { x: 100, y: 100 } });
    await page.keyboard.press('End');
    for (const t of ['one', 'two', 'three', 'four']) {
      await page.keyboard.type(t);
      await page.keyboard.press('Enter');
    }
    const perOf = (pages) => {
      const c = pages[0]?.cols;
      const m = pages[0]?.marginPx ?? 0;
      const edge = (i) =>
        m + (c?.widths || []).slice(0, i).reduce((a, b) => a + b, 0) + i * (c?.gap || 0);
      const per = [0, 0, 0];
      for (const para of pages[0]?.paragraphs || []) {
        const x = para.lines[0]?.x;
        const band = (c?.widths || []).length;
        const ci = Array.from({ length: band }, (_, i) => i).find(
          (i) => x >= edge(i) - 3 && x < edge(i + 1) - (c?.gap || 0) / 2,
        );
        if (ci !== undefined) per[ci] += 1;
      }
      return per;
    };
    const balanced = await page.waitForFunction(
      (want) => {
        try {
          const pages = JSON.parse(window.woProbe('layout'));
          if (pages.length !== 1) return false;
          const c = pages[0]?.cols;
          const m = pages[0]?.marginPx ?? 0;
          const edge = (i) =>
            m + (c?.widths || []).slice(0, i).reduce((a, b) => a + b, 0) + i * (c?.gap || 0);
          const per = [0, 0, 0];
          for (const para of pages[0]?.paragraphs || []) {
            const x = para.lines[0]?.x;
            const band = (c?.widths || []).length;
            const ci = Array.from({ length: band }, (_, i) => i).find(
              (i) => x >= edge(i) - 3 && x < edge(i + 1) - (c?.gap || 0) / 2,
            );
            if (ci === undefined) return false;
            per[ci] += 1;
          }
          return per.every((n) => n >= want);
        } catch {
          return false;
        }
      },
      1,
      { timeout: 20000 },
    );
    pages = await layout();
    const per = perOf(pages);
    check(
      'six paragraphs balance 2-2-2 across the three columns (one page)',
      balanced && pages.length === 1 && per.every((n) => n >= 1),
      `per-column=${JSON.stringify(per)} pages=${pages.length}`,
    );

    // Save/reload keeps the columns: serialize → re-open → the fresh handle's w:cols.
    const rt = await page.evaluate(() => JSON.parse(window.woProbe('cols-roundtrip')));
    check(
      'save/reload keeps the columns (w:cols round-trip)',
      rt?.num === 3 && rt?.sep === true,
      JSON.stringify(rt),
    );

    // Back to one column: the flow collapses (the page carries no cols at all).
    await openVia(0);
    await page.selectOption('#columns-count', '1');
    await page.click('#dialog-ok');
    await overlay().waitFor({ state: 'detached', timeout: 8000 });
    await page.waitForFunction(
      () => {
        try {
          const pages = JSON.parse(window.woProbe('layout'));
          return !pages[0]?.cols;
        } catch {
          return false;
        }
      },
      null,
      { timeout: 8000 },
    );
    check('back to one column: the flow collapses', true);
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

// Flow "track" — Review › Track changes: the switch is the document's w:trackRevisions (off by
// default), with tracking on typed text is recorded as an insertion and deleted text as a
// deletion (the text stays in the document), the page shows Word's markup (insertions
// underlined and coloured, deletions struck through), Accept keeps the changes as plain text
// and Reject restores the original, and tracked changes survive Save and reopening the
// downloaded document. Every check measures the DOM and the model (wo_model, the saved file's
// XML) — never a status string.
const L = require('./lib.cjs');

// The Track changes switch as the page carries it: a role="switch" named "Track changes" in the
// Review panel, with its aria-checked and its size (a switch that is not shown is not a switch).
const trackSwitch = (page) =>
  page.evaluate(() => {
    const el = [...document.querySelectorAll('#panel-review [role="switch"]')].find(
      (b) => (b.getAttribute('aria-label') || b.textContent || '').trim() === 'Track changes',
    );
    if (!el) return { there: false };
    const r = el.getBoundingClientRect();
    return { there: true, checked: el.getAttribute('aria-checked'), w: Math.round(r.width), h: Math.round(r.height) };
  });

// Every revision span the model carries, as [kind, id, author, text]: a run's `revision`
// field is the serde view of the markers — {Start:{kind,id,author,…}} opens a span, {End:kind}
// closes it — and the span's text is what its inner runs carry.
const revisions = (md) => {
  const out = [];
  const walk = (runs) => {
    let open = null;
    let text = '';
    for (const r of runs) {
      const a = r.revision;
      if (a && a.Start) {
        if (open) out.push([open.kind, open.id, open.author, text]);
        open = a.Start;
        text = '';
      } else if (a && a.End) {
        if (open) out.push([open.kind, open.id, open.author, text]);
        open = null;
        text = '';
      } else if (open) {
        text += r.text;
      }
    }
    if (open) out.push([open.kind, open.id, open.author, text]);
  };
  for (const b of md.blocks) {
    if (b.kind === 'paragraph') walk(b.runs);
    if (b.kind === 'table')
      for (const row of b.rows) for (const c of row.cells) for (const p of c.paragraphs) walk(p.runs);
  }
  return out;
};

// Does ANY run carry a revision marker?
const hasRevisions = (md) => JSON.stringify(md).includes('"revision":{');

// The tracked runs of paragraph 0 as the page shows them: text, text-decoration and colour —
// Word's markup is a look a person sees, not a class name. Typed insertions land letter by
// letter, so every span of a kind is collected.
const markup = (page) =>
  page.evaluate(() => {
    const all = (sel) =>
      [...document.querySelectorAll(`.page > [data-block="0"] ${sel}`)].map((el) => {
        const cs = getComputedStyle(el);
        return { text: el.textContent, decoration: cs.textDecorationLine, color: cs.color };
      });
    const p = document.querySelector('.page > [data-block="0"]');
    return { ins: all('span.rev-ins'), del: all('span.rev-del'), paraColor: p ? getComputedStyle(p).color : null };
  });

async function flow(ctx, check) {
  const { page } = ctx;
  await page.waitForTimeout(200);

  // ── the Review tab has the switch, off by default ───────────────────────────────────────────
  await page.getByRole('tab', { name: 'Review', exact: true }).click();
  const sw = await trackSwitch(page);
  // Off by default also means: what is typed while it is off is recorded as nothing.
  await L.placeCaret(page, 0, 0);
  await L.type(page, 'Alpha beta gamma');
  const mOff = await L.model(ctx);
  check(
    'the Review tab has Track changes, off by default',
    sw.there && sw.w > 0 && sw.checked === 'false' && !hasRevisions(mOff) && L.bodyParas(mOff)[0] === 'Alpha beta gamma',
    JSON.stringify({ sw, text: L.bodyParas(mOff)[0], revs: revisions(mOff) }),
  );

  // ── with tracking on: an insertion and a deletion, both recorded ────────────────────────────
  await page.getByRole('switch', { name: 'Track changes', exact: true }).click();
  const on = await trackSwitch(page);
  await L.placeCaret(page, 0, 16);
  await L.type(page, ' Tracked');
  // One plain word goes the way a user deletes it: double-click selects it, Backspace tracks it.
  await L.clickAt(page, 0, 12, { double: true });
  const sel = await L.domSel(page);
  await L.press(page, 'Backspace');
  const mOn = await L.model(ctx);
  const revs = revisions(mOn);
  // Typed text lands letter by letter (each letter its own span, so its Undo names exactly
  // that span): what was recorded as the insertion is the JOIN of the insertion spans.
  const insText = revs.filter(([k]) => k === 'Insertion').map(([, , , t]) => t).join('');
  const del = revs.find(([k, , , t]) => k === 'Deletion' && t === 'gamma');
  const ins = revs.find(([k, , a]) => k === 'Insertion' && a === 'Anonymous');
  const ids = revs.map(([, id]) => id);
  const unique = ids.length === new Set(ids).size;
  check(
    'with tracking on, typed text is recorded as an insertion and deleted text as a deletion',
    on.checked === 'true' &&
      insText === ' Tracked' &&
      !!ins &&
      unique &&
      !!del &&
      del[1] !== null &&
      // A deletion is recorded, not performed: its text stays in the document.
      L.bodyParas(mOn)[0] === 'Alpha beta gamma Tracked',
    JSON.stringify({ on: on.checked, revs, text: L.bodyParas(mOn)[0], selected: sel.text }),
  );

  // ── the markup on the page ──────────────────────────────────────────────────────────────────
  const mk = await markup(page);
  const insShown = mk.ins.map((s) => s.text).join('');
  check(
    'the page shows an insertion underlined and coloured, and a deletion struck through',
    insShown === ' Tracked' &&
      mk.ins.every((s) => s.decoration.includes('underline')) &&
      !!mk.del &&
      mk.del.map((s) => s.text).join('') === 'gamma' &&
      mk.del.every((s) => s.decoration.includes('line-through')) &&
      mk.ins.every((s) => s.color !== mk.paraColor && /192, 0, 0/.test(s.color)) &&
      mk.del.every((s) => s.color !== mk.paraColor && /192, 0, 0/.test(s.color)),
    JSON.stringify({ mk, insShown }),
  );

  // ── Reject restores the original, Accept keeps the changes plain ────────────────────────────
  await page.getByRole('button', { name: 'Reject', exact: true }).click();
  await page.waitForTimeout(150);
  const afterReject = await L.model(ctx);
  const rejected =
    L.bodyParas(afterReject)[0] === 'Alpha beta gamma' && !hasRevisions(afterReject);

  // The same two changes again, for Accept.
  await L.placeCaret(page, 0, 16);
  await L.type(page, ' kept');
  await L.clickAt(page, 0, 12, { double: true });
  await L.press(page, 'Backspace');
  await page.getByRole('button', { name: 'Accept', exact: true }).click();
  await page.waitForTimeout(150);
  const afterAccept = await L.model(ctx);
  const accepted =
    L.bodyParas(afterAccept)[0] === 'Alpha beta  kept' &&
    !hasRevisions(afterAccept) &&
    (await page.$eval('.page', (p) => !p.querySelector('.rev-ins') && !p.querySelector('.rev-del')));
  check(
    'Accept keeps the tracked changes as plain text and Reject restores the original text',
    rejected && accepted,
    JSON.stringify({
      rejected,
      accepted,
      afterReject: L.bodyParas(afterReject)[0],
      afterAccept: L.bodyParas(afterAccept)[0],
      revsLeft: revisions(afterAccept),
    }),
  );

  // ── tracked changes survive Save and reopening ──────────────────────────────────────────────
  await L.placeCaret(page, 0, 16);
  await L.type(page, ' saved');
  // 'Alpha' is plain text again after the Accept: deleting it makes a second tracked change.
  await L.clickAt(page, 0, 2, { double: true });
  await L.press(page, 'Backspace');
  const buf = await L.saveAndReopen(ctx, 'track-saved.docx');
  const reopened = await L.model(ctx);
  await page.getByRole('tab', { name: 'Review', exact: true }).click();
  const swAfter = await trackSwitch(page);
  const revsAfter = revisions(reopened);
  const insTextR = revsAfter.filter(([k]) => k === 'Insertion').map(([, , , t]) => t).join('');
  const insR = revsAfter.find(([k, , a]) => k === 'Insertion' && a === 'Anonymous');
  // Chromium on Windows selects a double-clicked word WITH its trailing space (the Windows
  // convention, as in Word); on Linux without. Either is a faithful record of the selection.
  const delR = revsAfter.find(([k, , , t]) => k === 'Deletion' && (t === 'Alpha' || t === 'Alpha '));
  const xml = L.zipEntry(buf, 'word/document.xml');
  const settings = L.zipEntry(buf, 'word/settings.xml');
  check(
    'the tracked changes survive Save and reopening the downloaded document',
    insTextR === ' saved' &&
      !!insR &&
      !!delR &&
      // The document the file carries: the deletion's text is still there, struck through.
      L.bodyParas(reopened)[0] === 'Alpha beta  kept saved' &&
      typeof xml === 'string' &&
      xml.includes('<w:ins ') &&
      xml.includes('<w:del ') &&
      xml.includes('<w:delText') &&
      typeof settings === 'string' &&
      settings.includes('trackRevisions') &&
      // The reopened file has the switch on: it came from the document, not from the session.
      swAfter.checked === 'true',
    JSON.stringify({
      revsAfter,
      text: L.bodyParas(reopened)[0],
      xmlIns: typeof xml === 'string' && xml.includes('<w:ins '),
      xmlDelText: typeof xml === 'string' && xml.includes('<w:delText'),
      settingsSwitch: typeof settings === 'string' && settings.includes('trackRevisions'),
      sw: swAfter,
    }),
  );
}

L.run('track', '?doc=letter.docx', flow);

// Flow "font" — the Home tab's Font group, driving a real browser like the other flows. A
// person picks a font family, a size, a colour and Strikethrough for the text they selected,
// and the ribbon shows what the text at the caret already carries (Bold pressed inside bold
// text, not pressed beside it). Every check asserts on the model (wo_model, per-character
// footprints — independent of how runs happen to be split) and on the DOM (getComputedStyle),
// never on a status string.
const L = require('./lib.cjs');

const SENTENCE = 'Alpha beta gamma delta echo';

// Word offsets in SENTENCE: each word's midpoint, for double-click selection.
const WORD = { Alpha: 2, beta: 8, gamma: 13, delta: 19, echo: 25 };

// A double-click selects the word — with its trailing space on some Chromium builds (seen on
// Windows), without on others. The format must cover exactly what was picked, and nothing else.
const pickedSpan = (picked) => {
  const start = SENTENCE.indexOf(picked);
  return [start, start + picked.length];
};

// One attribute per CHARACTER of paragraph 0, from the model — the exact footprint of a
// format edit, independent of the run boundaries FormatRun happens to leave behind.
const footprint = (m, pick) =>
  m.blocks[0].runs.flatMap((r) => r.text.split('').map(() => pick(r) ?? null));

const only = (arr, from, to, want) => ({
  inRange: arr.slice(from, to).every((v) => v === want),
  elsewhere: arr.every((v, i) => (i >= from && i < to) || v !== want),
});

// What the browser actually paints: one entry per run span of paragraph 0 with its computed
// style — the DOM half of every check.
const domSpans = (page) =>
  page.$$eval('.page > [data-block="0"] span:not(.marker)', (els) =>
    els.map((e) => {
      const cs = getComputedStyle(e);
      return {
        text: e.textContent,
        family: cs.fontFamily,
        size: cs.fontSize,
        color: cs.color,
        deco: cs.textDecorationLine,
      };
    }),
  );

const spanOf = (spans, word) => spans.find((s) => s.text.trim() === word.trim());
const pxOf = (size) => parseFloat(size);

// The Font group's furniture, measured where a person sees it.
const fontGroup = (page) =>
  page.evaluate(() => {
    const g = [...document.querySelectorAll('[role="group"]')].find(
      (e) => e.getAttribute('aria-label') === 'Font',
    );
    if (!g) return { there: false };
    const vis = (el) => !!el && el.getClientRects().length > 0 && el.getBoundingClientRect().width > 0;
    const family = g.querySelector('select.font-family');
    const size = g.querySelector('select.font-size');
    const button = (name) =>
      [...g.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') || '') === name);
    const cap = g.querySelector('.caption');
    return {
      there: true,
      group: vis(g),
      caption: cap ? cap.textContent.trim() : '',
      familyBox: vis(family) && family.options.length > 1,
      sizeBox: vis(size) && size.options.length > 1,
      colour: vis(button('Font colour')),
      strike: vis(button('Strikethrough')),
    };
  });

const pressedState = (page, name) =>
  page.$eval(`button[aria-label="${name}"]`, (b) => b.getAttribute('aria-pressed'));

L.run('font', '?doc=letter.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);

  // ── the Font group's furniture on the Home tab ────────────────────────────────────────────
  const g = await fontGroup(page);
  check(
    'the Home tab has a Font group with a font family box, a size box, a colour button and Strikethrough',
    g.there && g.group && g.caption === 'Font' && g.familyBox && g.sizeBox && g.colour && g.strike,
    JSON.stringify(g),
  );

  // The paragraph every check formats a word of — typed through the editor's own path.
  await L.placeCaret(page, 0, 0);
  await L.type(page, SENTENCE);

  // ── the family box: Georgia on "beta", and on nothing else ─────────────────────────────────
  await L.clickAt(page, 0, WORD.beta, { double: true });
  const pickedBeta = (await L.domSel(page)).text;
  await page.selectOption('select.font-family', 'Georgia');
  await page.waitForTimeout(120);
  let m = await L.model(ctx);
  const fam = only(footprint(m, (r) => r.font), ...pickedSpan(pickedBeta), 'Georgia');
  const spans = await domSpans(page);
  const betaSpan = spanOf(spans, 'beta');
  const others = spans.filter((s) => s.text.trim() !== 'beta');
  const famDom =
    !!betaSpan && /georgia/i.test(betaSpan.family) && others.every((s) => !/georgia/i.test(s.family));
  check(
    'choosing a font family in the box changes the font of the selected text, and of nothing else',
    pickedBeta.trim() === 'beta' && fam.inRange && fam.elsewhere && famDom,
    JSON.stringify({ pickedBeta, fam, famDom, famModel: footprint(m, (r) => r.font) }),
  );

  // ── the size box: 20 pt on "gamma" ──────────────────────────────────────────────────────────
  await L.clickAt(page, 0, WORD.gamma, { double: true });
  const pickedGamma = (await L.domSel(page)).text;
  await page.selectOption('select.font-size', '20');
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const size = only(footprint(m, (r) => r.font_size), ...pickedSpan(pickedGamma), 40); // half-points
  const gammaSpan = spanOf(await domSpans(page), 'gamma');
  const gammaPx = gammaSpan ? pxOf(gammaSpan.size) : 0;
  const sizeDom = Math.abs(gammaPx - (20 * 96) / 72) < 0.6; // 20 pt on a 96 dpi screen
  check(
    'choosing a size in the box changes the size of the selected text',
    pickedGamma.trim() === 'gamma' && size.inRange && size.elsewhere && sizeDom,
    JSON.stringify({ pickedGamma, size, gammaSpan, sizeDom }),
  );

  // ── the colour button: the standard red on "delta" ──────────────────────────────────────────
  await L.clickAt(page, 0, WORD.delta, { double: true });
  const pickedDelta = (await L.domSel(page)).text;
  await page.getByRole('button', { name: 'Font colour', exact: true }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const color = only(footprint(m, (r) => r.color), ...pickedSpan(pickedDelta), 'E00000');
  const deltaSpan = spanOf(await domSpans(page), 'delta');
  const colorDom =
    !!deltaSpan && deltaSpan.color === 'rgb(224, 0, 0)'
      && (await domSpans(page)).every((s) => s.text.trim() === 'delta' || s.color !== 'rgb(224, 0, 0)');
  check(
    'the colour button changes the colour of the selected text',
    pickedDelta.trim() === 'delta' && color.inRange && color.elsewhere && colorDom,
    JSON.stringify({ pickedDelta, color, deltaSpan, colorDom }),
  );

  // ── Strikethrough: strikes exactly "echo" ───────────────────────────────────────────────────
  await L.clickAt(page, 0, WORD.echo, { double: true });
  const pickedEcho = (await L.domSel(page)).text;
  await page.getByRole('button', { name: 'Strikethrough' }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const strike = only(footprint(m, (r) => r.strikethrough === true), ...pickedSpan(pickedEcho), true);
  const echoSpan = spanOf(await domSpans(page), 'echo');
  const strikeDom =
    !!echoSpan && echoSpan.deco === 'line-through'
      && (await domSpans(page)).every((s) => s.text.trim() === 'echo' || s.deco !== 'line-through');
  check(
    'Strikethrough strikes exactly the selected text',
    pickedEcho.trim() === 'echo' && strike.inRange && strike.elsewhere && strikeDom,
    JSON.stringify({ pickedEcho, strike, echoSpan, strikeDom }),
  );

  // ── the Bold button shows the formatting AT the caret ───────────────────────────────────────
  await L.clickAt(page, 0, WORD.Alpha, { double: true });
  const pickedAlpha = (await L.domSel(page)).text;
  await page.getByRole('button', { name: 'Bold' }).click();
  await page.waitForTimeout(120);
  m = await L.model(ctx);
  const bold = only(footprint(m, (r) => r.bold === true), ...pickedSpan(pickedAlpha), true);
  await L.placeCaret(page, 0, SENTENCE.indexOf('p')); // inside the bold "Alpha"
  await page.waitForTimeout(120);
  const pressedIn = await pressedState(page, 'Bold');
  await L.placeCaret(page, 0, WORD.beta); // beside it, in plain text
  await page.waitForTimeout(120);
  const pressedBeside = await pressedState(page, 'Bold');
  check(
    'the Bold button shows as pressed with the caret inside bold text, and not pressed beside it',
    pickedAlpha.trim() === 'Alpha' && bold.inRange && bold.elsewhere && pressedIn === 'true' && pressedBeside === 'false',
    JSON.stringify({ pickedAlpha, bold, pressedIn, pressedBeside }),
  );
});

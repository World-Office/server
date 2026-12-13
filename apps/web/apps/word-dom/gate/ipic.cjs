// Flow "ipic" — Insert › Picture, driving a real browser like the other flows. A person
// writes two lines, puts the caret at the end of the first, opens the Insert tab and clicks
// Picture — the browser's file chooser opens; they pick a PNG — and the picture sits in the
// document exactly where the caret was, between the two lines, shown on the page at the size
// the PNG carries (its IHDR, 9525 EMU to the pixel), with the caret right after it; the
// picture is in the file Save produces (a drawing, a media part, a relationship) and comes
// back on re-opening it. Every check asserts on the model (wo_model / wo_caret), on the file,
// and on the DOM as the browser lays it out (getBoundingClientRect, naturalWidth), never on a
// status string.
const zlib = require('zlib');
const L = require('./lib.cjs');

// The Insert tab of the tab strip (a `.tab` like File / Home / View).
const insertTab = (page) => page.locator('.tabs .tab', { hasText: /^Insert$/ });

// A tiny valid PNG of `w × h` pixels in one colour: signature, IHDR (8-bit RGB), one IDAT of
// filter-none rows, IEND — the bytes a person picks, and the bytes that must come back.
function png(w, h, [r, g, b]) {
  const table = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc32 = (buf) => {
    let c = 0xffffffff;
    for (const x of buf) c = table[(c ^ x) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type, 'ascii'), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(td));
    return Buffer.concat([len, td, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // colour type: truecolour
  const row = Buffer.alloc(1 + w * 3);
  for (let i = 0; i < w; i++) {
    row[1 + i * 3] = r;
    row[2 + i * 3] = g;
    row[3 + i * 3] = b;
  }
  const raw = Buffer.concat(Array.from({ length: h }, () => row));
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

const W = 120;
const H = 80;
const EMU = 9525;
const PNG = png(W, H, [0x2e, 0x74, 0xb5]);

// What the page paints for the picture at block `P`: the <img>'s box, its natural size and
// the blocks around it.
const shown = (page, P) =>
  page.$eval(`.page > [data-block="${P}"]`, (p) => {
    const img = p.querySelector('img');
    if (!img) return { there: false, html: p.innerHTML.slice(0, 80) };
    const r = img.getBoundingClientRect();
    const page = p.closest('.page');
    const pr = page.getBoundingClientRect();
    const cs = getComputedStyle(page);
    const prev = p.previousElementSibling;
    const next = p.nextElementSibling;
    return {
      there: true,
      w: r.width,
      h: r.height,
      natural: [img.naturalWidth, img.naturalHeight],
      attrs: [img.getAttribute('width'), img.getAttribute('height')],
      src: img.src.slice(0, 22),
      complete: img.complete,
      inPage: r.left >= pr.left + parseFloat(cs.paddingLeft) - 1 && r.right <= pr.right - parseFloat(cs.paddingRight) + 1,
      afterPrev: prev ? r.top >= prev.getBoundingClientRect().bottom - 1 : null,
      beforeNext: next ? r.bottom <= next.getBoundingClientRect().top + 1 : null,
    };
  });

// The picture as the model carries it at block `P`: an `image` block (what InsertImage
// lands) with the PNG's bytes and extents, or a paragraph whose run embeds it (how a
// parsed document carries a picture) — both with the same extents.
const pictureAt = (m, P, bytes, widthEmu, heightEmu) => {
  const b = m.blocks[P];
  if (!b) return { there: false };
  if (b.kind === 'image') {
    return {
      there: true,
      kind: 'image',
      bytes: Buffer.from(b.bytes).equals(bytes),
      extent: [b.width_emu, b.height_emu],
      wrap: b.wrap_mode,
    };
  }
  if (b.kind === 'paragraph') {
    const run = b.runs.find((x) => x.image_rid);
    return run
      ? { there: true, kind: 'paragraph', rid: run.image_rid, extent: [run.image_width_emu, run.image_height_emu] }
      : { there: false, kind: 'paragraph' };
  }
  return { there: false, kind: b.kind };
};

L.run('ipic', '?doc=letter.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);
  let m = await L.model(ctx);
  const opened = JSON.stringify(L.bodyParas(m)) === '[""]';
  check('a new document from the template opens as one empty paragraph', opened, JSON.stringify(L.bodyParas(m)));

  // Two lines, the caret at the end of the first — the picture must land between them.
  await L.placeCaret(page, 0, 0);
  await L.type(page, 'Above the picture');
  await L.press(page, 'Enter');
  await L.type(page, 'Below the picture');
  const LINES = ['Above the picture', 'Below the picture'];
  const AT = 0;
  const P = 1; // where the picture lands
  await L.placeCaret(page, AT, LINES[AT].length);
  await page.waitForTimeout(100);
  m = await L.model(ctx);
  const twoLines = JSON.stringify(L.bodyParas(m)) === JSON.stringify(LINES) && (await L.call(ctx, 'wo_caret')) === `${AT}:${LINES[AT].length}`;

  // ── the Insert tab: a Picture button that opens a file chooser ─────────────────────────────
  await insertTab(page).click();
  await page.waitForTimeout(100);
  const btn = await page.evaluate(() => {
    const tabs = [...document.querySelectorAll('.tabs .tab')];
    const t = tabs.find((e) => e.textContent.trim() === 'Insert');
    const g = [...document.querySelectorAll('[role="group"]')].find((e) => e.getAttribute('aria-label') === 'Illustrations');
    const b = g && g.querySelector('button[aria-label="Picture"]');
    if (!t || !b) return { there: false, tabNames: tabs.map((e) => e.textContent.trim()) };
    const svg = b.querySelector('svg');
    const r = svg ? svg.getBoundingClientRect() : null;
    const panel = document.getElementById('panel-insert');
    return {
      there: true,
      tabSelected: t.getAttribute('aria-pressed') === 'true' || t.getAttribute('aria-selected') === 'true',
      visible: b.getClientRects().length > 0 && b.getBoundingClientRect().width > 0,
      icon: r ? [Math.round(r.width), Math.round(r.height)] : null,
      currentColor: svg ? svg.outerHTML.includes('currentColor') : false,
      label: (b.querySelector('.lbl') || b).textContent.trim(),
      caption: (g.querySelector('.caption') || g).textContent.trim(),
      insidePanel: b.getBoundingClientRect().right <= panel.getBoundingClientRect().right + 1,
      tableKept: !![...document.querySelectorAll('[role="group"]')].find((e) => e.getAttribute('aria-label') === 'Tables'),
      accepts: [...panel.querySelectorAll('input[type="file"]')].map((i) => i.getAttribute('accept')),
    };
  });
  // Clicking Picture opens the browser's own chooser (Playwright intercepts it) — and the
  // document keeps the caret, as every ribbon command does.
  let chooser = null;
  let chooserError = '';
  try {
    [chooser] = await Promise.all([
      page.waitForEvent('filechooser', { timeout: 5000 }),
      page.getByRole('button', { name: 'Picture', exact: true }).click(),
    ]);
  } catch (e) {
    chooserError = e.message.split('\n')[0];
  }
  const chooserInput = chooser
    ? await chooser.element().evaluate((i) => ({ type: i.type, accept: i.getAttribute('accept'), multiple: i.hasAttribute('multiple') }))
    : null;
  const caretKept = await L.call(ctx, 'wo_caret');
  const focused = await page.evaluate(() => !!document.activeElement && document.activeElement.classList.contains('page'));
  check(
    'the Insert tab has a Picture button that opens a file chooser',
    twoLines && btn.there && btn.tabSelected && btn.visible && btn.icon && btn.icon[0] >= 16 && btn.icon[0] <= 20 && btn.icon[1] >= 16 && btn.icon[1] <= 20
      && btn.currentColor && btn.label === 'Picture' && btn.caption === 'Illustrations' && btn.insidePanel && btn.tableKept
      && !!chooserInput && chooserInput.type === 'file' && /^image\/\*$/.test(chooserInput.accept || '') && !chooserInput.multiple
      && caretKept === `${AT}:${LINES[AT].length}` && focused,
    JSON.stringify({ btn, chooserInput, chooserError, caretKept, focused }),
  );
  if (!chooser) return;

  // ── pick the PNG: the picture lands at the caret ───────────────────────────────────────────
  await chooser.setFiles({ name: 'swatch.png', mimeType: 'image/png', buffer: PNG });
  await page.waitForFunction(() => document.querySelectorAll('.page > [data-block]').length === 3, null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const pic = pictureAt(m, P, PNG, W * EMU, H * EMU);
  const caret = await L.call(ctx, 'wo_caret');
  const dom = await page.$$eval('.page > [data-block]', (els) => els.map((e) => [e.tagName, e.getAttribute('data-block'), !!e.querySelector('img'), e.textContent.replace(/\u200B/g, '')]));
  const imgSrc = await page.$eval(`.page > [data-block="${P}"] img`, (i) => i.src.slice(0, 30)).catch(() => '');
  check(
    'choosing a PNG puts the picture into the document at the caret',
    m.blocks.length === 3 && pic.there && pic.kind === 'image' && pic.bytes && JSON.stringify(pic.extent) === JSON.stringify([W * EMU, H * EMU]) && pic.wrap === 'inline'
      && JSON.stringify(L.bodyParas(m)) === JSON.stringify(LINES) && caret === `${P + 1}:0`
      && JSON.stringify(dom) === JSON.stringify([['P', '0', false, LINES[0]], ['P', '1', true, ''], ['P', '2', false, LINES[1]]])
      && imgSrc.startsWith('data:image/png;base64,'),
    JSON.stringify({ blocks: m.blocks.length, pic, bodyParas: L.bodyParas(m), caret, dom, imgSrc }),
  );

  // ── the page shows it at the size it was given ─────────────────────────────────────────────
  const s = await shown(page, P);
  check(
    'the page shows the picture at the size it was given',
    s.there && Math.abs(s.w - W) <= 0.5 && Math.abs(s.h - H) <= 0.5 && JSON.stringify(s.natural) === JSON.stringify([W, H])
      && s.attrs[0] === String(W) && s.attrs[1] === String(H) && s.complete && s.inPage && s.afterPrev && s.beforeNext,
    JSON.stringify(s),
  );

  // Extra (not in the manifest): the caret is after the picture — the next keystroke lands at
  // the start of the line below it — and Undo takes that keystroke back.
  await L.type(page, 'X');
  m = await L.model(ctx);
  // (bodyParas lists the paragraphs only — the picture block is not among them)
  const typedBelow = L.bodyParas(m)[1] === `X${LINES[1]}` && (await L.call(ctx, 'wo_caret')) === '2:1';
  await L.press(page, 'Control+z');
  m = await L.model(ctx);
  const typedUndone = JSON.stringify(L.bodyParas(m)) === JSON.stringify(LINES) && (await L.call(ctx, 'wo_caret')) === `${P + 1}:0`;
  check('the caret sits right after the picture: the next keystroke lands in the line below it', typedBelow && typedUndone, JSON.stringify({ typedBelow, typedUndone }));

  // Extra (not in the manifest): a caret INSIDE a line splits it — the picture sits between
  // the halves, exactly where the caret was.
  await L.placeCaret(page, 0, 5);
  await insertTab(page).click();
  await page.waitForTimeout(100);
  const [chooser2] = await Promise.all([
    page.waitForEvent('filechooser', { timeout: 5000 }),
    page.getByRole('button', { name: 'Picture', exact: true }).click(),
  ]);
  await chooser2.setFiles({ name: 'swatch.png', mimeType: 'image/png', buffer: PNG });
  await page.waitForFunction(() => document.querySelectorAll('.page > [data-block]').length === 5, null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const SPLIT = ['Above', ' the picture', LINES[1]];
  const midPic = pictureAt(m, 1, PNG, W * EMU, H * EMU);
  const splitOk = m.blocks.length === 5 && JSON.stringify(L.bodyParas(m)) === JSON.stringify(SPLIT)
    && m.blocks[1].kind === 'image' && m.blocks[3].kind === 'image' && midPic.bytes && (await L.call(ctx, 'wo_caret')) === '2:0'
    && (await shown(page, 1)).w === W;
  // … and Undo takes the picture and the split back, Redo brings both back.
  await L.press(page, 'Control+z');
  await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const undone2 = JSON.stringify(L.bodyParas(m)) === JSON.stringify(LINES) && m.blocks.length === 3 && m.blocks[P].kind === 'image'
    && (await L.call(ctx, 'wo_caret')) === '0:5';
  await L.press(page, 'Control+Shift+z');
  await L.press(page, 'Control+Shift+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const redone2 = m.blocks.length === 5 && JSON.stringify(L.bodyParas(m)) === JSON.stringify(SPLIT) && m.blocks[1].kind === 'image' && m.blocks[3].kind === 'image';
  check('a caret inside a line splits it around the picture, and Undo / Redo take both back and forth', splitOk && undone2 && redone2, JSON.stringify({ splitOk, midPic, undone2, redone2, bodyParas: L.bodyParas(m) }));
  // Back to the one picture between the two lines.
  await L.press(page, 'Control+z');
  await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const backToOne = m.blocks.length === 3 && JSON.stringify(L.bodyParas(m)) === JSON.stringify(LINES) && m.blocks[P].kind === 'image';
  check('Undo removes the split picture and leaves the first one in place', backToOne, JSON.stringify({ backToOne, bodyParas: L.bodyParas(m) }));

  // Extra (not in the manifest): Undo removes the picture and puts the caret back where it
  // was; Redo brings the picture back onto the page (and the caret where the undo found it).
  await L.placeCaret(page, AT, LINES[AT].length);
  await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const undone = m.blocks.length === 2 && JSON.stringify(L.bodyParas(m)) === JSON.stringify(LINES) && (await L.call(ctx, 'wo_caret')) === `${AT}:${LINES[AT].length}`
    && (await page.$$('.page > [data-block] img')).length === 0;
  await L.press(page, 'Control+Shift+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const redone = m.blocks.length === 3 && pictureAt(m, P, PNG, W * EMU, H * EMU).kind === 'image' && (await L.call(ctx, 'wo_caret')) === `${AT}:${LINES[AT].length}`
    && (await page.$$('.page > [data-block] img')).length === 1;
  check('Undo removes the picture and puts the caret back, Redo brings the picture back', undone && redone, JSON.stringify({ undone, redone }));

  // Extra (not in the manifest): a picture at the END of the document gets an empty paragraph
  // after it to type in — Word always leaves one — and the caret lands in it; Undo takes the
  // typed text, the paragraph and the picture back.
  await L.placeCaret(page, 2, LINES[1].length);
  await insertTab(page).click();
  await page.waitForTimeout(100);
  const [chooser3] = await Promise.all([
    page.waitForEvent('filechooser', { timeout: 5000 }),
    page.getByRole('button', { name: 'Picture', exact: true }).click(),
  ]);
  await chooser3.setFiles({ name: 'swatch.png', mimeType: 'image/png', buffer: PNG });
  await page.waitForFunction(() => document.querySelectorAll('.page > [data-block]').length === 5, null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(150);
  await L.type(page, 'Tail');
  m = await L.model(ctx);
  const atEnd = m.blocks.length === 5 && m.blocks[3].kind === 'image' && pictureAt(m, 3, PNG, W * EMU, H * EMU).bytes
    && L.paraText(m.blocks[4]) === 'Tail' && L.bodyParas(m).join('\n') === [...LINES, 'Tail'].join('\n') && (await L.call(ctx, 'wo_caret')) === '4:4'
    && (await shown(page, 3)).w === W;
  for (let i = 0; i < 'Tail'.length + 2; i++) await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const endUndone = m.blocks.length === 3 && m.blocks[1].kind === 'image' && JSON.stringify(L.bodyParas(m)) === JSON.stringify(LINES)
    && (await L.call(ctx, 'wo_caret')) === `2:${LINES[1].length}`;
  check('a picture at the end of the document gets an empty paragraph after it, where the caret lands', atEnd && endUndone, JSON.stringify({ atEnd, endUndone, bodyParas: L.bodyParas(m), caret: await L.call(ctx, 'wo_caret') }));

  // Extra (not in the manifest): a caret at the START of a line puts the picture before the
  // line — where the caret is, not after the line's end.
  await L.placeCaret(page, 2, 0);
  await page.waitForTimeout(100);
  const [chooser4] = await Promise.all([
    page.waitForEvent('filechooser', { timeout: 5000 }),
    page.getByRole('button', { name: 'Picture', exact: true }).click(),
  ]);
  await chooser4.setFiles({ name: 'swatch.png', mimeType: 'image/png', buffer: PNG });
  await page.waitForFunction(() => document.querySelectorAll('.page > [data-block]').length === 4, null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const atStart = m.blocks.length === 4 && m.blocks[1].kind === 'image' && m.blocks[2].kind === 'image'
    && pictureAt(m, 2, PNG, W * EMU, H * EMU).bytes && L.paraText(m.blocks[3]) === LINES[1] && (await L.call(ctx, 'wo_caret')) === '3:0'
    && (await shown(page, 2)).w === W;
  await L.press(page, 'Control+z');
  await page.waitForTimeout(150);
  m = await L.model(ctx);
  const startUndone = m.blocks.length === 3 && m.blocks[1].kind === 'image' && JSON.stringify(L.bodyParas(m)) === JSON.stringify(LINES) && (await L.call(ctx, 'wo_caret')) === '2:0';
  check('a caret at the start of a line puts the picture before the line', atStart && startUndone, JSON.stringify({ atStart, startUndone, bodyParas: L.bodyParas(m), caret: await L.call(ctx, 'wo_caret') }));

  // ── Save → reopen: the picture is in the file and comes back ───────────────────────────────
  await insertTab(page).click(); // leave the Insert tab before the download
  await page.getByRole('tab', { name: 'Home' }).click();
  const saved = await L.saveAndReopen(ctx, 'ipic-saved.docx');
  await page.waitForTimeout(300);
  m = await L.model(ctx);
  const names = L.zipEntryNames(saved);
  const mediaName = names.find((n) => /^word\/media\/.*\.png$/.test(n));
  const mediaBytes = mediaName ? L.zipEntryBuffer(saved, mediaName) : null;
  const documentXml = L.zipEntry(saved, 'word/document.xml') || '';
  const relsXml = L.zipEntry(saved, 'word/_rels/document.xml.rels') || '';
  const typesXml = L.zipEntry(saved, '[Content_Types].xml') || '';
  const blipAt = documentXml.indexOf('<a:blip');
  const rid = blipAt > 0 ? (documentXml.slice(blipAt).match(/r:embed="([^"]+)"/) || [])[1] : null;
  const rel = rid ? new RegExp(`<Relationship Id="${rid}" Type="[^"]*/image" Target="media/[^"]*\\.png"/>`).test(relsXml) : false;
  // The drawing sits INSIDE a paragraph (a w:drawing is a run's content), with the picture's
  // extents, and a picture fill that resolves through the relationship.
  const pStart = blipAt > 0 ? documentXml.lastIndexOf('<w:p>', blipAt) : -1;
  const pEnd = blipAt > 0 ? documentXml.indexOf('</w:p>', blipAt) : -1;
  const ours = pStart >= 0 && pEnd > pStart ? documentXml.slice(pStart, pEnd + 6) : '';
  const mediaTarget = mediaName ? mediaName.replace(/^word\//, '') : '';
  const fileOk = !!mediaName && !!mediaBytes && mediaBytes.equals(PNG) && rel && relsXml.includes(`Target="${mediaTarget}"`)
    && typesXml.includes('<Default Extension="png" ContentType="image/png"/>')
    && ours.includes(`<wp:extent cx="${W * EMU}" cy="${H * EMU}"/>`) && ours.includes(`<a:ext cx="${W * EMU}" cy="${H * EMU}"/>`) && ours.includes('r:embed="')
    && documentXml.indexOf('Above the picture') < pStart && documentXml.indexOf('Below the picture') > pEnd;
  const reopened = pictureAt(m, P, PNG, W * EMU, H * EMU);
  const reopenedDom = await shown(page, P);
  const reopenedOk = reopened.there && reopened.kind === 'paragraph' && reopened.rid === rid
    && JSON.stringify(reopened.extent) === JSON.stringify([W * EMU, H * EMU])
    && L.bodyParas(m).filter((t) => t).join('\n') === LINES.join('\n') && m.blocks.length === 3
    && reopenedDom.there && Math.abs(reopenedDom.w - W) <= 0.5 && Math.abs(reopenedDom.h - H) <= 0.5 && JSON.stringify(reopenedDom.natural) === JSON.stringify([W, H])
    && reopenedDom.afterPrev && reopenedDom.beforeNext;
  check(
    'the picture survives Save and reopening the downloaded document',
    fileOk && reopenedOk,
    JSON.stringify({ mediaName, mediaLen: mediaBytes && mediaBytes.length, rid, rel, ours: ours.slice(0, 400), reopened, reopenedDom, bodyParas: L.bodyParas(m) }),
  );
});

// Shared helpers for the word-dom gate flows — the binding done gate for Word (server/AGENTS.md,
// "DONE MEANS USER OUTCOMES"). A flow asserts on the DOCUMENT (the model, and the file the Save
// button produces, re-opened) and on the DOM — never on #status.
const { chromium } = require('@playwright/test');
const fs = require('fs');
const path = require('path');

// common.sh serves dist/ and runs the flow from the crate dir: cwd/dist is the served root, and
// the wasm module is whatever .js trunk put there (its name is hashed).
const DIST = path.join(process.cwd(), 'dist');
const JS = fs.readdirSync(DIST).find((f) => f.endsWith('.js'));

// Open the editor at `query` (e.g. '?doc=letter.docx' — the product's own boot path) and wait
// until the page is mounted. Opening a URL must mount the editor by itself: a real page has no
// console to call mount() from.
async function open(url, query = '') {
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, acceptDownloads: true });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await page.goto(url + query, { waitUntil: 'load' });
  await page.waitForSelector('.page', { timeout: 20000 });
  return { browser, context: ctx, page, errors, url, mod: url + JS };
}

// The wasm module's exported functions (wo_model, wo_caret, ...).
const call = (ctx, fn, ...args) =>
  ctx.page.evaluate(async ({ src, fn, args }) => (await import(src))[fn](...args), { src: ctx.mod, fn, args });

const model = async (ctx) => JSON.parse(await call(ctx, 'wo_model'));

const paraText = (p) => p.runs.map((r) => r.text).join('');

// Text of every top-level paragraph, in document order.
const bodyParas = (md) => md.blocks.filter((b) => b.kind === 'paragraph').map(paraText);

// Text of one cell's paragraphs: `table` is the block index, as in the DOM's data-block.
const cellParas = (md, table, row, cell) =>
  md.blocks[table].rows[row].cells[cell].paragraphs.map(paraText);

const domBodyParas = (page) =>
  page.$$eval('.page > p[data-block]', (els) => els.map((e) => e.textContent.replace(/\u200B/g, '')));

const domCellParas = (page, table, row, cell) =>
  page.$$eval(
    `.page > [data-block="${table}"] [data-cell="${row}:${cell}"] [data-cell-para]`,
    (els) => els.map((e) => e.textContent.replace(/\u200B/g, '')),
  );

// Text of every cell of a table, row by row (each cell flattened to one string).
const domCells = (page, table) =>
  page.$$eval(`.page > [data-block="${table}"] td`, (els) => els.map((e) => e.textContent.replace(/\u200B/g, '')));

// What the user sees selected — independent of the model's own caret bookkeeping.
const domSel = (page) =>
  page.evaluate(() => {
    const s = getSelection();
    return { text: s.toString(), collapsed: s.isCollapsed };
  });

// Put the caret at a model offset of a top-level paragraph, the way a click would. `cell` =
// [table, row, column] reaches into a cell paragraph.
async function placeCaret(page, block, offset, cell) {
  await page.focus('.page');
  const ok = await page.evaluate(({ block, offset, cell }) => {
    const p = cell
      ? document.querySelector(`.page > [data-block="${cell[0]}"] [data-cell="${cell[1]}:${cell[2]}"] [data-cell-para="${block}"]`)
      : document.querySelector(`.page > [data-block="${block}"]`);
    const tw = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
    let n;
    let seen = 0;
    while ((n = tw.nextNode())) {
      if (n.parentElement.classList.contains('marker')) continue;
      const len = n.data.replace(/\u200B/g, '').length;
      if (seen + len >= offset) {
        const domOff = offset - seen + (n.data[0] === '\u200B' ? 1 : 0);
        const r = document.createRange();
        r.setStart(n, domOff);
        r.collapse(true);
        const s = getSelection();
        s.removeAllRanges();
        s.addRange(r);
        return true;
      }
      seen += len;
    }
    // An empty paragraph may have no text node at all: the caret goes into the <p> itself,
    // which is what a click there does.
    const r = document.createRange();
    r.setStart(p, 0);
    r.collapse(true);
    const s = getSelection();
    s.removeAllRanges();
    s.addRange(r);
    return true;
  }, { block, offset, cell });
  if (!ok) throw new Error(`placeCaret: no paragraph ${block}`);
}

const type = (page, text) => page.keyboard.type(text);
const press = (page, key) => page.keyboard.press(key);

// Put text (and, like a copy from a web page, HTML) on the clipboard, then paste with Ctrl+V —
// the browser's own paste pipeline, not a hand-made event.
async function paste(ctx, { text, html }) {
  await ctx.context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: ctx.url });
  await ctx.page.evaluate(async ({ text, html }) => {
    const item = { 'text/plain': new Blob([text], { type: 'text/plain' }) };
    if (html) item['text/html'] = new Blob([html], { type: 'text/html' });
    await navigator.clipboard.write([new ClipboardItem(item)]);
  }, { text, html });
  await ctx.page.keyboard.press('Control+V');
}

// A real mouse click where `placeCaret` would put the caret — the way a user does it.
// `double` selects the word under the point; `cell` = [table, row, column].
async function clickAt(page, block, offset, { double = false, cell } = {}) {
  await placeCaret(page, block, offset, cell);
  const b = await page.evaluate(() => {
    const r = getSelection().getRangeAt(0).cloneRange();
    r.collapse(true);
    // A click only lands inside the viewport: bring the target into view first.
    r.startContainer.parentElement.scrollIntoView({ block: 'center' });
    const b = r.getBoundingClientRect();
    return { x: b.left + 1, y: b.top + b.height / 2 };
  });
  if (double) await page.mouse.dblclick(b.x, b.y);
  else await page.mouse.click(b.x, b.y);
}

// Click the real Save button, keep the downloaded file in the served root under `name`, and
// re-open it the way a user would (the ?doc= boot path).
async function saveAndReopen(ctx, name) {
  const [download] = await Promise.all([
    ctx.page.waitForEvent('download'),
    ctx.page.click('header button:has-text("Save")'),
  ]);
  const file = path.join(DIST, name);
  await download.saveAs(file);
  await ctx.page.goto(`${ctx.url}?doc=${name}`, { waitUntil: 'load' });
  await ctx.page.waitForSelector('.page > p[data-block]', { timeout: 20000 });
  return fs.readFileSync(file);
}

// The entry names of a zip file (a .docx), read from its local file headers — so a flow can
// assert on the file Save produced (e.g. that it carries word/numbering.xml) without a zip
// dependency. Entry names are stored uncompressed in the headers, so a plain scan finds them.
function zipEntryNames(buf) {
  const names = [];
  for (let i = 0; i + 30 <= buf.length; i++) {
    if (buf[i] !== 0x50 || buf[i + 1] !== 0x4b || buf[i + 2] !== 0x03 || buf[i + 3] !== 0x04) continue;
    const nameLen = buf.readUInt16LE(i + 26);
    const extraLen = buf.readUInt16LE(i + 28);
    names.push(buf.subarray(i + 30, i + 30 + nameLen).toString('utf8'));
    i += 29 + nameLen + extraLen;
  }
  return names;
}

// The bytes of one zip entry, inflated — for entries a .docx stores with deflate (XML parts).
const zlib = require('zlib');
function zipEntry(buf, name) {
  for (let i = 0; i + 30 <= buf.length; i++) {
    if (buf[i] !== 0x50 || buf[i + 1] !== 0x4b || buf[i + 2] !== 0x03 || buf[i + 3] !== 0x04) continue;
    const method = buf.readUInt16LE(i + 8);
    const size = buf.readUInt32LE(i + 18);
    const nameLen = buf.readUInt16LE(i + 26);
    const extraLen = buf.readUInt16LE(i + 28);
    const entryName = buf.subarray(i + 30, i + 30 + nameLen).toString('utf8');
    const start = i + 30 + nameLen + extraLen;
    if (entryName === name) {
      const data = buf.subarray(start, start + size);
      return method === 8 ? zlib.inflateRawSync(data).toString('utf8') : data.toString('utf8');
    }
    i = start + size - 1;
  }
  return null;
}

function checks(label) {
  let failed = 0;
  return {
    check(name, ok, detail) {
      console.log(`${ok ? 'PASS' : 'FAIL'} ${label}: ${name}${detail ? ' — ' + detail : ''}`);
      if (!ok) failed++;
    },
    async close(ctx) {
      if (ctx) {
        this.check('no page errors', ctx.errors.length === 0, ctx.errors.join(' | '));
        await ctx.browser.close();
      }
      console.log(failed ? `FLOW ${label}: ${failed} FAILED` : `FLOW ${label}: OK`);
      return failed ? 1 : 0;
    },
  };
}

async function run(label, query, flow) {
  // The flow's exit code IS the gate result (common.sh reports it): never leave it at 0 on failure.
  try {
    const c = checks(label);
    let ctx;
    try {
      ctx = await open(process.argv[2], query);
    } catch (e) {
      c.check('opening the URL mounts the editor', false, e.message.split('\n')[0]);
      process.exitCode = await c.close(undefined);
      return;
    }
    try {
      await flow(ctx, c.check);
    } catch (e) {
      c.check('flow ran to the end', false, e.message.split('\n')[0]);
    }
    process.exitCode = await c.close(ctx);
  } catch (e) {
    console.log(`FAIL ${label}: harness crashed — ${e.message.split('\n')[0]}`);
    process.exitCode = 1;
  }
}

module.exports = { DIST, open, call, model, paraText, bodyParas, cellParas, domBodyParas, domCellParas, domCells, domSel, placeCaret, clickAt, type, press, paste, saveAndReopen, run };
// Added for the para flow (helpers are only ever added here — never a changed line).
module.exports.zipEntryNames = zipEntryNames;
module.exports.zipEntry = zipEntry;
// Added for the ipic flow: the RAW bytes of one zip entry, inflated — `zipEntry` above decodes
// as UTF-8, which only suits XML parts; a picture's media part must come back byte for byte.
function zipEntryBuffer(buf, name) {
  for (let i = 0; i + 30 <= buf.length; i++) {
    if (buf[i] !== 0x50 || buf[i + 1] !== 0x4b || buf[i + 2] !== 0x03 || buf[i + 3] !== 0x04) continue;
    const method = buf.readUInt16LE(i + 8);
    const size = buf.readUInt32LE(i + 18);
    const nameLen = buf.readUInt16LE(i + 26);
    const extraLen = buf.readUInt16LE(i + 28);
    const entryName = buf.subarray(i + 30, i + 30 + nameLen).toString('utf8');
    const start = i + 30 + nameLen + extraLen;
    if (entryName === name) {
      const data = buf.subarray(start, start + size);
      return method === 8 ? zlib.inflateRawSync(data) : Buffer.from(data);
    }
    i = start + size - 1;
  }
  return null;
}
module.exports.zipEntryBuffer = zipEntryBuffer;

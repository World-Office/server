/**
 * pdf-glue.js — the ONE piece of JavaScript glue of the pdf-leptos app.
 *
 * Lives in `pdfjs/` next to the vendored pdf.js module (`pdf.min.mjs` +
 * `pdf.worker.min.mjs` + `standard_fonts/`), which trunk copies verbatim into `dist/`
 * (see the `copy-dir` link in index.html). The wasm module dynamically imports THIS file
 * (src/pdfjs.rs: `import(new URL('pdfjs/pdf-glue.js', document.baseURI))`) and calls the
 * exports below through js-sys — everything else (boot, state, commands, canvas paint,
 * status line) is Rust.
 *
 * Mirrors the React reference app's PdfViewer.tsx: getDocument({ data }) → per-page
 * `page.render(...)` onto a canvas → getImageData → RGBA bytes back to Rust, and
 * getTextContent() for the text layer (one item per string, y flipped to top-origin).
 */

let pdfjs = null;
let doc = null;

async function load() {
  if (!pdfjs) {
    pdfjs = await import(new URL('pdf.min.mjs', import.meta.url));
    pdfjs.GlobalWorkerOptions.workerSrc = new URL('pdf.worker.min.mjs', import.meta.url).href;
  }
  return pdfjs;
}

const here = () => new URL('.', import.meta.url).href;

/** Open PDF bytes. Returns the page count. A previous document is destroyed. */
export async function open(bytes) {
  const m = await load();
  if (doc && doc.destroy) {
    try { doc.destroy(); } catch (_) { /* the old doc may already be gone */ }
    doc = null;
  }
  const task = m.getDocument({
    data: new Uint8Array(bytes), // getDocument may detach the buffer — hand it a copy
    standardFontDataUrl: here() + 'standard_fonts/',
  });
  doc = await task.promise;
  return doc.numPages;
}

/**
 * Render page `n` (1-based) at `scale` (canvas px per pdf pt) into an offscreen canvas,
 * return the RGBA bytes (width×height×4). The width is agreed with Rust: it asks for a
 * target width and derives the scale from the page width in pt.
 */
export async function render(n, scale) {
  if (!doc) throw new Error('no pdf document is open');
  const p = await doc.getPage(n);
  const v = p.getViewport({ scale });
  const c = document.createElement('canvas');
  c.width = Math.max(1, Math.round(v.width));
  c.height = Math.max(1, Math.round(v.height));
  const ctx = c.getContext('2d');
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, c.width, c.height);
  // Both spellings are passed so pdf.js 4.x (canvasContext) and 6.x (canvas) both bind.
  await p.render({ canvasContext: ctx, canvas: c, viewport: v }).promise;
  return new Uint8Array(ctx.getImageData(0, 0, c.width, c.height).data);
}

/**
 * The page's text items in PDF pt, y already flipped to top-origin:
 * `{ str, x, y, w, h }` — pdf.js gives transform e/f = baseline position (y up).
 */
export async function text(n, page_height_pt) {
  if (!doc) throw new Error('no pdf document is open');
  const p = await doc.getPage(n);
  const tc = await p.getTextContent();
  const items = [];
  for (const it of tc.items) {
    if (!it.str || !it.str.trim()) continue;
    const h = Math.max(it.height || 0, Math.abs(it.transform[3]) || 0);
    items.push({
      str: it.str,
      x: it.transform[4],
      y: page_height_pt - it.transform[5] - h,
      w: it.width || 0,
      h,
    });
  }
  return items;
}

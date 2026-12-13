// Flow "gui" — the page furniture a person sees first: the toolbar sits on the top edge of the
// window, the document scrolls underneath it and the window itself never scrolls, at every window
// size. Nothing here reads a status string: it measures where the chrome is on screen.
const L = require('./lib.cjs');

// Where the chrome is, in CSS pixels from the top-left of the window.
const chrome = (page) =>
  page.evaluate(() => {
    const header = document.querySelector('header');
    const pages = document.querySelector('#pages');
    const root = document.scrollingElement;
    return {
      headerTop: Math.round(header.getBoundingClientRect().top),
      headerHeight: Math.round(header.getBoundingClientRect().height),
      pagesTop: Math.round(pages.getBoundingClientRect().top),
      windowScrolls: root.scrollHeight > root.clientHeight,
      scrollY: Math.round(window.scrollY),
      pagesScrolls: pages.scrollHeight > pages.clientHeight,
    };
  });

L.run('gui', '?doc=demo.docx', async (ctx, check) => {
  const { page } = ctx;
  await page.waitForTimeout(200);
  let c = await chrome(page);
  check('the toolbar sits on the top edge of the window', c.headerTop === 0, JSON.stringify(c));
  check('the document area starts right below the toolbar', c.pagesTop === c.headerHeight, JSON.stringify(c));
  check('opening a document does not scroll the window', c.scrollY === 0 && !c.windowScrolls, JSON.stringify(c));
  check('the document area scrolls on its own', c.pagesScrolls, JSON.stringify(c));
  await page.evaluate(() => {
    const p = document.querySelector('#pages');
    p.scrollTop = p.scrollHeight;
  });
  await page.waitForTimeout(100);
  c = await chrome(page);
  check('scrolling the document leaves the toolbar where it is', c.headerTop === 0 && !c.windowScrolls, JSON.stringify(c));
  await page.setViewportSize({ width: 1920, height: 1080 });
  await page.waitForTimeout(150);
  c = await chrome(page);
  check('the toolbar is on top at 1920x1080 too', c.headerTop === 0 && c.scrollY === 0, JSON.stringify(c));
});

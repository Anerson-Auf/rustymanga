function collectChapter() {
  const page = new URL(location.href);
  const rules = {
    'mangabuff.ru': [/^\/manga\/[^/]+\/[^/]+\/[^/]+/, '.reader__item img'],
    'remanga.org': [/^\/manga\/[^/]+\/ch\d+/, 'img[src*="/images/"], img[data-src*="/images/"], [class*="Reader"] img, [class*="reader"] img'],
    'mangalib.me': [/^\/(?:ru\/)?(?:manga\/)?[^/]+\/read\/v[^/]+\/c[^/]+/, 'img[src*="/chapters/"], img[data-src*="/chapters/"], .reader-view img'],
    'slashlib.me': [/^\/(?:ru\/)?(?:manga\/)?[^/]+\/read\/v[^/]+\/c[^/]+/, 'img[src*="/chapters/"], img[data-src*="/chapters/"], .reader-view img'],
    'com-x.life': [/^\/reader\/\d+\/\d+/, 'img[src*="/comix/"], img[data-src*="/comix/"]'],
    'readmanga.me': [/\/vol\d+\/[\d.]+/, '#mangaPicture, .mangaPicture, #reader img, .reader img, img.pageImage']
  };
  const rule = rules[page.hostname];
  if (!rule || page.protocol !== 'https:' || page.port || !rule[0].test(page.pathname)) return null;
  const bid = page.searchParams.get('bid');
  const chapter = page.origin + page.pathname + (/^\d+$/.test(bid) ? '?bid=' + bid : '');
  const pages = new Set();
  for (const img of document.querySelectorAll(rule[1])) {
    if (img.tagName !== 'IMG' || img.closest('aside, nav, header, footer, [class*="avatar"]')) continue;
    const source = img.dataset.src || img.dataset.original || img.currentSrc || img.getAttribute('src');
    if (!source || (img.naturalWidth && img.naturalWidth < 160 && !img.dataset.src)) continue;
    try {
      const url = new URL(source, page.origin);
      if (url.protocol !== 'https:' || url.username || url.password || url.port ||
          /(?:placeholder|loading|\/covers?\/|\/avatar|\.svg$)/i.test(url.pathname)) continue;
      if ([...url.searchParams.keys()].some(k => /^(?:access_token|password|cookie|session|authorization)$/i.test(k))) continue;
      if (page.hostname === 'remanga.org' && !/\/(?:images|chapters)\//.test(url.pathname)) continue;
      if (['mangalib.me', 'slashlib.me', 'mangabuff.ru'].includes(page.hostname) && !url.pathname.includes('/chapters/')) continue;
      url.hash = '';
      pages.add(url.href);
      if (pages.size > 1500) return null;
    } catch {}
  }
  return {chapter, pages: [...pages]};
}

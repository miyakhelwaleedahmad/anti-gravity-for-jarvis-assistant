function (css, direction) {
  
  // HELPERS

  const before = window.scrollY;
  const root = document.scrollingElement || document.documentElement;
  const max = Math.max(0, get(Element.prototype, 'scrollHeight', root) - window.innerHeight);
  if (css) {
    const el = find(css);
    if (!el) return { ok: false, why: 'it is no longer on the page' };
    call(Element.prototype, 'scrollIntoView', el, { block: 'center', behavior: 'instant' });
    const r = call(Element.prototype, 'getBoundingClientRect', el);
    return { ok: true, before, after: window.scrollY, max, inView: r.bottom > 0 && r.top < window.innerHeight };
  }
  const step = Math.round(window.innerHeight * 0.8);
  const top = direction === 'up' ? before - step : direction === 'top' ? 0 : direction === 'bottom' ? max : before + step;
  window.scrollTo({ top, behavior: 'instant' });
  return { ok: true, before, after: window.scrollY, max };
}

function (css, kind, fp) {
  
  // HELPERS

  const el = find(css);
  if (!el) return { found: false, why: 'it is no longer on the page' };
  if (fingerprint(el, kind) !== fp) return { found: false, why: 'it changed since JARVIS looked at the page' };
  call(Element.prototype, 'scrollIntoView', el, { block: 'center', inline: 'center', behavior: 'instant' });
  const r = call(Element.prototype, 'getBoundingClientRect', el);
  const shown = typeof Element.prototype.checkVisibility === 'function'
    ? call(Element.prototype, 'checkVisibility', el, { opacityProperty: true, visibilityProperty: true, checkOpacity: true, checkVisibilityCSS: true })
    : true;
  const visible = shown && r.width > 0 && r.height > 0;
  const disabled = el.disabled === true || attr(el, 'aria-disabled') === 'true';
  const x = r.left + r.width / 2;
  const y = r.top + r.height / 2;
  const hit = call(Document.prototype, 'elementFromPoint', document, x, y);
  const labels = el.labels ? Array.from(el.labels) : [];
  const covered = visible && !(hit === el || contains(el, hit) || labels.some((l) => hit === l || contains(l, hit)));
  return { found: true, visible, disabled, covered, x, y, url: location.href.slice(0, 500) };
}

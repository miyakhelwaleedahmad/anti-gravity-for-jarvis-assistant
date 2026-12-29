(() => {
  const get = (proto, name, obj) => Object.getOwnPropertyDescriptor(proto, name).get.call(obj);
  const nav = performance.getEntriesByType('navigation')[0];
  const status = nav && typeof nav.responseStatus === 'number' ? nav.responseStatus : 0;
  if (location.protocol !== 'chrome-error:') return { status, error: '' };
  const body = get(Document.prototype, 'body', document);
  const text = body ? String(get(HTMLElement.prototype, 'innerText', body)) : '';
  const code = text.match(/\b(?:NET::)?ERR_[A-Z0-9_]+\b/);
  return { status, error: code ? code[0] : 'ERR_FAILED' };
})()

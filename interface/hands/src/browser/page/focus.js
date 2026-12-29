function (css, clear) {
  
  // HELPERS

  const el = find(css);
  if (!el) return { focused: false, editable: false };
  const editable = el.isContentEditable === true;
  const textual = el instanceof HTMLTextAreaElement
    || (el instanceof HTMLInputElement && ['text', 'search', 'email', 'url', 'tel', 'number'].includes(el.type));
  if (!editable && !textual) return { focused: false, editable: false };
  call(HTMLElement.prototype, 'focus', el);
  if (editable) {
    const selection = getSelection();
    selection.selectAllChildren(el);
    if (!clear) selection.collapseToEnd();
  } else if (clear) {
    const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, '');
    call(EventTarget.prototype, 'dispatchEvent', el, new Event('input', { bubbles: true }));
  } else {
    try { const n = String(el.value).length; el.setSelectionRange(n, n); } catch (e) { /* email and number have no caret API */ }
  }
  return { focused: get(Document.prototype, 'activeElement', document) === el, editable: true };
}

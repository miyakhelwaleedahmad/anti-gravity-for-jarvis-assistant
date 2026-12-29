function (css, wanted) {
  
  // HELPERS

  const el = find(css);
  if (!(el instanceof HTMLSelectElement)) return { ok: false, why: 'it is not a list to choose from' };
  const options = Array.from(el.options);
  const want = String(wanted).trim().toLowerCase();
  const option = options.find((o) => o.value === wanted) || options.find((o) => clip(o.text, 100).toLowerCase() === want);
  if (!option) return { ok: false, why: 'it has no such option', options: options.slice(0, 20).map((o) => clip(o.text, 60)) };
  if (option.disabled) return { ok: false, why: 'that option cannot be chosen' };
  Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, option.value);
  call(EventTarget.prototype, 'dispatchEvent', el, new Event('input', { bubbles: true }));
  call(EventTarget.prototype, 'dispatchEvent', el, new Event('change', { bubbles: true }));
  return { ok: true, value: option.value, text: clip(option.text, 60) };
}

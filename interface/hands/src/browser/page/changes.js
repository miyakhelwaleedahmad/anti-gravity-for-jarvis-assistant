function (css) {
  
  // HELPERS

  const w = globalThis.__jarvisWatch || { mutations: 0 };
  const el = find(css);
  return {
    mutations: w.mutations,
    url: location.href.slice(0, 500),
    checkedChanged: !!el && w.checked !== undefined && el.checked !== w.checked,
    checked: el ? el.checked === true : false,
    focused: !!el && get(Document.prototype, 'activeElement', document) === el,
  };
}

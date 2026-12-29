function (css) {
  
  // HELPERS

  const el = find(css);
  if (globalThis.__jarvisObserver) globalThis.__jarvisObserver.disconnect();
  globalThis.__jarvisWatch = { mutations: 0, checked: el ? el.checked : undefined };
  globalThis.__jarvisObserver = new MutationObserver((list) => { globalThis.__jarvisWatch.mutations += list.length; });
  globalThis.__jarvisObserver.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  return true;
}

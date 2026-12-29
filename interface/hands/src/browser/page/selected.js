function (css) {
  
  // HELPERS

  const el = find(css);
  return el instanceof HTMLSelectElement ? el.value : null;
}

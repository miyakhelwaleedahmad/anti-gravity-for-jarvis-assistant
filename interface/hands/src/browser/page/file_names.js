function (css) {
  
  // HELPERS

  const el = find(css);
  return el instanceof HTMLInputElement && el.files ? Array.from(el.files).map((f) => f.name) : null;
}

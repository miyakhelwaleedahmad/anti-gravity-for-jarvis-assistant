function (css, text, whole) {
  
  // HELPERS

  const el = find(css);
  if (!el) return false;
  if (el.isContentEditable) return String(textOf(el)).includes(text);
  const value = String(el.value);
  return whole ? value === text : value.endsWith(text);
}

(() => {
  
  // HELPERS

  const VALUE_TYPES = new Set(['text', 'search', 'select-one']);
  const form = (name, f) => get(HTMLFormElement.prototype, name, f);
  const info = (el, kind, extra) => Object.assign({ kind, css: cssPath(el), fp: fingerprint(el, kind), label: clip(labelFor(el, kind), 80), tag: tagOf(el) }, extra || {});
  const field = (e) => {
    const type = clip(e.type || (e.isContentEditable ? 'contenteditable' : tagOf(e)), 20).toLowerCase();
    const out = { label: labelOf(e) || clip(attr(e, 'aria-label'), 80), name: clip(attr(e, 'name'), 60), type, required: e.required === true };
    if (VALUE_TYPES.has(type)) out.value = clip(e.value, 100);
    out.info = info(e, 'field', { type, credential: credential(e), search: search(e), inForm: !!formOf(e), passwordForm: passwordForm(e) });
    return out;
  };
  const headings = all('h1, h2, h3', 30).map((h) => ({ level: tagOf(h), text: clip(textOf(h), 120), info: info(h, 'heading') }));
  const hrefOf = (a) => (a instanceof HTMLAnchorElement ? a.href : String(attr(a, 'href') || ''));
  const links = all('a[href]', 50).map((a) => ({
    text: clip(textOf(a) || attr(a, 'aria-label'), 80),
    href: hrefOf(a).slice(0, 300),
    info: info(a, 'link', { href: hrefOf(a).slice(0, 300), download: call(Element.prototype, 'hasAttribute', a, 'download') }),
  }));
  const buttons = all('button, input[type=submit], input[type=button], input[type=reset], input[type=image], [role=button]', 40).map((b) => ({
    text: labelFor(b, 'button'),
    type: clip(b.type || attr(b, 'role'), 20),
    disabled: b.disabled === true,
    submits: submits(b),
    info: info(b, 'button', { submits: submits(b), passwordForm: passwordForm(b) }),
  }));
  const forms = all('form', 10).map((f) => ({
    action: String(form('action', f)).slice(0, 300),
    method: clip(form('method', f), 10),
    fields: formFields(f).filter((e) => tagOf(e) !== 'button' && !['submit', 'button', 'reset', 'image'].includes(e.type)).slice(0, 30).map(field),
    info: info(f, 'form'),
  }));
  const loose = all('input, select, textarea, [contenteditable=""], [contenteditable="true"], [role=textbox]', 200)
    .filter((e) => !formOf(e) && !['submit', 'button', 'reset', 'image', 'hidden'].includes(e.type)).slice(0, 20).map(field);
  const tables = all('table', 5).map((t) => {
    const rows = Array.from(t.rows);
    const headerRow = t.tHead && t.tHead.rows[0] ? t.tHead.rows[0] : rows.find((r) => r.querySelector('th'));
    const header = headerRow ? Array.from(headerRow.cells).map((c) => clip(textOf(c), 60)) : [];
    const rest = rows.filter((r) => r !== headerRow).slice(0, 5).map((r) => Array.from(r.cells).slice(0, 10).map((c) => clip(textOf(c), 60)));
    return { caption: clip(t.caption ? textOf(t.caption) : '', 120), header, rows: rest, totalRows: rows.length, info: info(t, 'table') };
  });
  return { title: pageTitle(), url: location.href.slice(0, 500), headings, links, buttons, forms, fields: loose, tables };
})()

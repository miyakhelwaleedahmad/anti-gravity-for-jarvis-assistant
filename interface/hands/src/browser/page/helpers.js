  const get = (proto, name, obj) => Object.getOwnPropertyDescriptor(proto, name).get.call(obj);
  const call = (proto, name, obj, ...args) => proto[name].apply(obj, args);
  const attr = (el, name) => call(Element.prototype, 'getAttribute', el, name);
  const all = (selector, max) => Array.from(call(Document.prototype, 'querySelectorAll', document, selector)).slice(0, max);
  const find = (css) => { try { return call(Document.prototype, 'querySelector', document, css); } catch (e) { return null; } };
  const body = get(Document.prototype, 'body', document);
  const tagOf = (el) => String(get(Element.prototype, 'tagName', el)).toLowerCase();
  const idOf = (el) => get(Element.prototype, 'id', el);
  const contains = (outer, inner) => !!inner && call(Node.prototype, 'contains', outer, inner);
  const textOf = (el) => (!el ? '' : el instanceof HTMLElement ? get(HTMLElement.prototype, 'innerText', el) : get(Node.prototype, 'textContent', el));
  const clip = (s, n) => String(s == null ? '' : s).replace(/\s+/g, ' ').trim().slice(0, n);
  const pageTitle = () => clip(get(Document.prototype, 'title', document), 200);
  const uniqueId = (el) => {
    const id = idOf(el);
    return id && all('#' + CSS.escape(id), 2).length === 1 ? '#' + CSS.escape(id) : '';
  };
  const cssPath = (el) => {
    const parts = [];
    let node = el;
    while (node && node !== body && parts.length < 8) {
      const id = uniqueId(node);
      if (id) { parts.unshift(id); break; }
      let part = tagOf(node);
      const parent = get(Node.prototype, 'parentElement', node);
      if (parent) {
        const same = Array.from(get(Element.prototype, 'children', parent)).filter((c) => tagOf(c) === part);
        if (same.length > 1) part += ':nth-of-type(' + (same.indexOf(node) + 1) + ')';
      }
      parts.unshift(part);
      node = parent;
    }
    return (parts[0] && parts[0].startsWith('#') ? '' : 'body > ') + parts.join(' > ');
  };
  const labelOf = (el) => {
    if (el.labels && el.labels.length) return clip(textOf(el.labels[0]), 80);
    return clip(attr(el, 'aria-label') || attr(el, 'placeholder') || attr(el, 'title'), 80);
  };
  const formOf = (el) => (el.form instanceof HTMLFormElement ? el.form : call(Element.prototype, 'closest', el, 'form'));
  const formFields = (f) => (f ? Array.from(get(HTMLFormElement.prototype, 'elements', f)) : []);
  const passwordForm = (el) => formFields(formOf(el)).some((e) => e.type === 'password');
  const submits = (el) => {
    const tag = tagOf(el);
    const type = String(el.type || '').toLowerCase();
    if (tag === 'button') return type === 'submit' && !!formOf(el);
    if (tag === 'input') return (type === 'submit' || type === 'image') && !!formOf(el);
    return false;
  };
  const CREDENTIAL_AUTOCOMPLETE = /^(current-password|new-password|one-time-code|cc-number|cc-csc|cc-exp|cc-exp-month|cc-exp-year)$/i;
  const CREDENTIAL_WORDS = /pass ?word|passwd|passcode|\bpin\b(?! ?code)|\bcvv\b|\bcvc\b|security code|card ?number|one.?time|\botp\b|\b2fa\b|verification code|auth(?:entication)? code/i;
  const credential = (el) => el.type === 'password'
    || CREDENTIAL_AUTOCOMPLETE.test(String(attr(el, 'autocomplete') || '').trim().split(/\s+/).pop())
    || CREDENTIAL_WORDS.test([attr(el, 'name'), idOf(el), labelOf(el), attr(el, 'placeholder'), attr(el, 'aria-label')].join(' '));
  const search = (el) => el.type === 'search' || attr(el, 'role') === 'searchbox'
    || /search|query|^q$/i.test([attr(el, 'name'), idOf(el), attr(el, 'placeholder'), attr(el, 'aria-label')].join(' '));
  const labelFor = (el, kind) => kind === 'link' ? clip(textOf(el) || attr(el, 'aria-label'), 80)
    : kind === 'button' ? clip(textOf(el) || (tagOf(el) === 'input' ? el.value : '') || attr(el, 'aria-label'), 80)
    : kind === 'field' ? labelOf(el) : clip(textOf(el), 80);
  /** What an element is, so that a later action can tell it is still the same one. */
  const fingerprint = (el, kind) => [kind, tagOf(el), String(el.type || ''), String(attr(el, 'name') || ''), idOf(el),
    kind === 'link' ? String(attr(el, 'href') || '') : '', clip(labelFor(el, kind), 40),
    submits(el), passwordForm(el), kind === 'field' && credential(el)].join('|');

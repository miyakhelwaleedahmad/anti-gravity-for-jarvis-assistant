/**
 * control/obscura/obscuraTools.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The Obscura tools JARVIS may use (Phase D, owner-approved 2026-12-11): a
 * fixed allow-list of 22 of Obscura v0.2.9's 38 standard tools, named
 * `obscura_…`. The 38 are all accounted for: 22 available + 7 disabled + 9
 * deferred.
 *
 *  - Disabled (owner's rule), 7 of the 38: JavaScript (browser_evaluate,
 *    browser_wait_for_function), cookies and storage (5 tools).
 *  - Also disabled: web_search, Obscura's optional 39th tool. It is not one of
 *    the 38: Obscura lists it only when started with OBSCURA_WEB_SEARCH=keenable,
 *    which JARVIS never gives it.
 *  - Deferred to the Phase E review, 9 of the 38: clicking, typing, forms, the
 *    network and console logs, PDF.
 *  - A tool is used only when Obscura lists it with the v0.2.9 schema below; a
 *    changed or new tool is not used until reviewed. Obscura's `--slim` is not
 *    a restriction, so the list is enforced here, before anything is sent.
 *  - Inputs: the schema's types, required fields and ranges, JARVIS's own
 *    limits, and no unknown fields.
 *  - Addresses: http and https only; private and local addresses are refused,
 *    and a page that ends on one is closed (Obscura also blocks them itself).
 *  - Navigation: a 30 s "navigation exceeded …ms deadline" is not a failure
 *    when the page has loaded; JARVIS reads the page once to tell (Phase C,
 *    finding F1). A navigation is never sent twice.
 *
 * Phase D does not register these with JARVIS's tool registry: the planner,
 * risk engine and approvals see them from Phase E.
 */

import { OUTCOME_UNKNOWN_MARK } from '../../core/outcomeUnknown.js';
import { isPrivateAddress, urlProblem } from '../../security/browserPolicy.js';
import { ObscuraError, obscuraSupervisor, type ObscuraCallResult, type ObscuraSupervisor, type ObscuraTurn } from './obscuraSupervisor.js';

type Kind = 'navigate' | 'read' | 'wait' | 'view' | 'tabs';
interface Schema { type: string; properties: Record<string, Prop>; required?: string[]; additionalProperties?: boolean }
interface Prop { type?: string; enum?: string[]; minimum?: number; exclusiveMinimum?: number; maximum?: number; description?: string }
export interface AllowedTool { readonly name: string; readonly obscura: string; readonly kind: Kind; readonly schema: Schema }

/** The 22 tools, with their input schemas exactly as Obscura v0.2.9 lists them. */
export const OBSCURA_ALLOWED: readonly AllowedTool[] = Object.freeze([
  { name: 'obscura_navigate', obscura: 'browser_navigate', kind: 'navigate', schema: {"type": "object", "properties": {"url": {"type": "string", "description": "URL to navigate to"}, "waitUntil": {"type": "string", "enum": ["load", "domcontentloaded", "networkidle0"], "description": "Navigation wait condition (default: load)"}}, "required": ["url"]} },
  { name: 'obscura_back', obscura: 'browser_back', kind: 'navigate', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_forward', obscura: 'browser_forward', kind: 'navigate', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_reload', obscura: 'browser_reload', kind: 'navigate', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_close', obscura: 'browser_close', kind: 'navigate', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_snapshot', obscura: 'browser_snapshot', kind: 'read', schema: {"type": "object", "properties": {"max_chars": {"type": "number", "minimum": 0, "description": "Character budget shared by whole control descriptions and visible body text (default: 4000); URL and title are separately capped at 256 characters each"}}, "additionalProperties": false} },
  { name: 'obscura_markdown', obscura: 'browser_markdown', kind: 'read', schema: {"type": "object", "properties": {"max_chars": {"type": "number", "description": "Truncate to this many characters (default 4000)"}}} },
  { name: 'obscura_links', obscura: 'browser_links', kind: 'read', schema: {"type": "object", "properties": {"limit": {"type": "number", "description": "Max number of links to return (default 100)"}, "internal_only": {"type": "boolean", "description": "If true, only return links on the same origin as the current page"}}} },
  { name: 'obscura_interactive_elements', obscura: 'browser_interactive_elements', kind: 'read', schema: {"type": "object", "properties": {"limit": {"type": "number", "description": "Max number of elements (default 100)"}}} },
  { name: 'obscura_detect_forms', obscura: 'browser_detect_forms', kind: 'read', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_get_attribute', obscura: 'browser_get_attribute', kind: 'read', schema: {"type": "object", "properties": {"ref": {"type": "string"}, "selector": {"type": "string"}, "attribute": {"type": "string", "description": "Attribute name (e.g. href, value, src)"}}, "required": ["attribute"]} },
  { name: 'obscura_count', obscura: 'browser_count', kind: 'read', schema: {"type": "object", "properties": {"selector": {"type": "string"}}, "required": ["selector"]} },
  { name: 'obscura_extract', obscura: 'browser_extract', kind: 'read', schema: {"type": "object", "properties": {"schema": {"type": "object", "description": "Map of field_name to CSS selector. Suffix selector with '@attr' for attribute, suffix field name with '[]' for array."}}, "required": ["schema"]} },
  { name: 'obscura_search', obscura: 'browser_search', kind: 'read', schema: {"type": "object", "properties": {"query": {"type": "string"}, "case_sensitive": {"type": "boolean"}, "limit": {"type": "number", "description": "Max matches to return (default 10)"}, "context_chars": {"type": "number", "description": "Chars on each side of the match (default 80)"}}, "required": ["query"]} },
  { name: 'obscura_wait_for', obscura: 'browser_wait_for', kind: 'wait', schema: {"type": "object", "properties": {"selector": {"type": "string", "description": "CSS selector to wait for"}, "timeout": {"type": "number", "description": "Timeout in seconds (default: 30)"}}, "required": ["selector"]} },
  { name: 'obscura_wait_for_text', obscura: 'browser_wait_for_text', kind: 'wait', schema: {"type": "object", "properties": {"text": {"type": "string"}, "timeout": {"type": "number", "description": "Seconds (default 30)"}}, "required": ["text"]} },
  { name: 'obscura_scroll', obscura: 'browser_scroll', kind: 'view', schema: {"type": "object", "properties": {"direction": {"type": "string", "enum": ["top", "bottom", "up", "down", "left", "right"]}, "amount": {"type": "number", "description": "Pixels (default: one viewport)"}, "ref": {"type": "string", "description": "Optional element to scroll into view"}, "selector": {"type": "string"}}} },
  { name: 'obscura_screenshot', obscura: 'browser_screenshot', kind: 'view', schema: {"type": "object", "properties": {"width": {"type": "number", "exclusiveMinimum": 0, "maximum": 32768, "description": "Optional CSS-pixel capture width"}, "height": {"type": "number", "exclusiveMinimum": 0, "maximum": 32768, "description": "Optional CSS-pixel capture height"}}, "additionalProperties": false} },
  { name: 'obscura_tab_new', obscura: 'browser_tab_new', kind: 'tabs', schema: {"type": "object", "properties": {"url": {"type": "string", "description": "Optional URL to navigate the new tab to"}}} },
  { name: 'obscura_tab_list', obscura: 'browser_tab_list', kind: 'tabs', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_tab_switch', obscura: 'browser_tab_switch', kind: 'tabs', schema: {"type": "object", "properties": {"tab_id": {"type": "string"}}, "required": ["tab_id"]} },
  { name: 'obscura_tab_close', obscura: 'browser_tab_close', kind: 'tabs', schema: {"type": "object", "properties": {"tab_id": {"type": "string"}}} },
] as AllowedTool[]);

/** Never used (owner's rule): 7 standard tools (JavaScript, cookies, storage), and web_search, the optional 39th tool. */
export const OBSCURA_DISABLED: readonly string[] = Object.freeze([
  'browser_evaluate', 'browser_wait_for_function',
  'browser_get_cookies', 'browser_set_cookie', 'browser_clear_cookies', 'browser_storage_state', 'browser_set_storage_state',
  'web_search',
]);

/** Left for the Phase E review: they change pages, can submit forms, or may show tokens. */
export const OBSCURA_DEFERRED: readonly string[] = Object.freeze([
  'browser_click', 'browser_fill', 'browser_type', 'browser_press_key', 'browser_select_option', 'browser_fill_form',
  'browser_network_requests', 'browser_console_messages', 'browser_pdf',
]);

const DISABLED_WHY: Record<string, string> = {
  browser_evaluate: 'JARVIS does not run JavaScript in Obscura',
  browser_wait_for_function: 'JARVIS does not run JavaScript in Obscura',
  web_search: 'it sends searches to a third party (Keenable)',
};
const disabledWhy = (raw: string) => DISABLED_WHY[raw] ?? 'JARVIS does not read or change cookies or stored sessions in Obscura';

/** JARVIS's own bounds, on top of the schema. */
const LIMITS: Record<string, Record<string, { max?: number; min?: number; maxLength?: number }>> = {
  obscura_navigate: { url: { maxLength: 2_048 } },
  obscura_snapshot: { max_chars: { max: 20_000 } },
  obscura_markdown: { max_chars: { min: 0, max: 20_000 } },
  obscura_links: { limit: { min: 1, max: 500 } },
  obscura_interactive_elements: { limit: { min: 1, max: 500 } },
  obscura_get_attribute: { ref: { maxLength: 100 }, selector: { maxLength: 500 }, attribute: { maxLength: 100 } },
  obscura_count: { selector: { maxLength: 500 } },
  obscura_search: { query: { maxLength: 500 }, limit: { min: 1, max: 100 }, context_chars: { min: 0, max: 500 } },
  obscura_wait_for: { selector: { maxLength: 500 }, timeout: { min: 0, max: 30 } },
  obscura_wait_for_text: { text: { maxLength: 500 }, timeout: { min: 0, max: 30 } },
  obscura_scroll: { amount: { min: 0, max: 100_000 }, ref: { maxLength: 100 }, selector: { maxLength: 500 } },
  obscura_screenshot: { width: { max: 3_840 }, height: { max: 3_840 } },
  obscura_tab_new: { url: { maxLength: 2_048 } },
  obscura_tab_switch: { tab_id: { maxLength: 100 } },
  obscura_tab_close: { tab_id: { maxLength: 100 } },
};
const EXTRACT_FIELDS = 50;
const TEXT_LIMIT = 50_000;
const IMAGE_LIMIT = 10_000_000;

export type ObscuraOutcome = 'done' | 'loaded' | 'failed' | 'unknown' | 'refused';
export interface ObscuraResult {
  ok: boolean;
  outcome: ObscuraOutcome;
  tool: string;
  /** Obscura's text (page text is the page's own words: untrusted), or why not. */
  text: string;
  /** What JARVIS checked afterwards. */
  evidence?: string;
  images?: Array<{ data: string; mimeType: string }>;
  page?: { url: string; title: string };
}

const result = (tool: string, outcome: ObscuraOutcome, text: string, extra: Partial<ObscuraResult> = {}): ObscuraResult =>
  ({ ok: outcome === 'done' || outcome === 'loaded', outcome, tool, text, ...extra });

/** JSON with sorted keys: Obscura's serializer may order keys differently from its source. */
function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(',')}]`;
  if (value && typeof value === 'object') {
    return `{${Object.keys(value).sort().map((k) => `${JSON.stringify(k)}:${canonical((value as Record<string, unknown>)[k])}`).join(',')}}`;
  }
  return JSON.stringify(value);
}
const sameSchema = (a: unknown, b: unknown) => canonical(a) === canonical(b);

// ── Which tools ──────────────────────────────────────────────────────────────

/** The allowed tools Obscura offers now with the reviewed schema (starts Obscura). */
export async function obscuraTools(sup: ObscuraSupervisor = obscuraSupervisor): Promise<Array<{ name: string; description: string; inputSchema: Schema }>> {
  const listed = await sup.tools();
  return OBSCURA_ALLOWED.flatMap((t) => {
    const theirs = listed.find((l) => l.name === t.obscura);
    return theirs && sameSchema(theirs.inputSchema, t.schema)
      ? [{ name: t.name, description: String(theirs.description ?? ''), inputSchema: t.schema }]
      : [];
  });
}

function notAvailable(name: string): string | undefined {
  if (OBSCURA_ALLOWED.some((t) => t.name === name)) return undefined;
  const raw = name.startsWith('obscura_') ? `browser_${name.slice('obscura_'.length)}` : name;
  if (name === 'obscura_web_search') return `"${name}" is not available: ${disabledWhy('web_search')}.`;
  if (OBSCURA_DISABLED.includes(raw)) return `"${name}" is not available: ${disabledWhy(raw)}.`;
  if (OBSCURA_DEFERRED.includes(raw)) return `"${name}" is not available yet: it waits for the owner's review (Phase E).`;
  const allowed = OBSCURA_ALLOWED.find((t) => t.obscura === name);
  if (allowed) return `"${name}" is Obscura's own name; JARVIS uses it as "${allowed.name}".`;
  return `"${name || '(no name)'}" is not an Obscura tool JARVIS uses.`;
}

// ── Inputs ───────────────────────────────────────────────────────────────────

const isPlain = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const typeOk = (type: string | undefined, v: unknown): boolean =>
  type === 'string' ? typeof v === 'string'
    : type === 'number' ? typeof v === 'number' && Number.isFinite(v)
    : type === 'boolean' ? typeof v === 'boolean'
    : type === 'object' ? isPlain(v)
    : type === 'array' ? Array.isArray(v)
    : true;

/** Why `args` is refused for `tool`, or undefined. */
function inputProblem(tool: AllowedTool, args: unknown): string | undefined {
  if (!isPlain(args)) return 'its input must be an object';
  const props = tool.schema.properties;
  for (const key of Object.keys(args)) if (!(key in props)) return `"${key}" is not one of its inputs (${Object.keys(props).join(', ') || 'it takes none'})`;
  for (const key of tool.schema.required ?? []) if (args[key] === undefined) return `"${key}" is required`;
  const limits = LIMITS[tool.name] ?? {};
  for (const [key, value] of Object.entries(args)) {
    if (value === undefined) continue;
    const p = props[key]!;
    if (!typeOk(p.type, value)) return `"${key}" must be a ${p.type}`;
    if (p.enum && !p.enum.includes(value as string)) return `"${key}" must be one of ${p.enum.join(', ')}`;
    const lim = limits[key] ?? {};
    if (typeof value === 'number') {
      const min = Math.max(p.minimum ?? -Infinity, lim.min ?? -Infinity);
      if (value < min) return `"${key}" must be at least ${min}`;
      if (p.exclusiveMinimum !== undefined && value <= p.exclusiveMinimum) return `"${key}" must be more than ${p.exclusiveMinimum}`;
      const max = Math.min(p.maximum ?? Infinity, lim.max ?? Infinity);
      if (value > max) return `"${key}" must be at most ${max}`;
    }
    if (typeof value === 'string' && lim.maxLength !== undefined && value.length > lim.maxLength) return `"${key}" must be at most ${lim.maxLength} characters`;
  }
  if (tool.name === 'obscura_get_attribute' && args['ref'] === undefined && args['selector'] === undefined) return 'give "ref" or "selector"';
  if (tool.name === 'obscura_extract') {
    const fields = Object.entries(args['schema'] as Record<string, unknown>);
    if (fields.length === 0 || fields.length > EXTRACT_FIELDS) return `"schema" must have 1 to ${EXTRACT_FIELDS} fields`;
    const bad = fields.find(([, sel]) => typeof sel !== 'string' || sel.length === 0 || sel.length > 500);
    if (bad) return `"schema": field "${bad[0].slice(0, 40)}" must be a CSS selector of at most 500 characters`;
  }
  return undefined;
}

/** A private, loopback, link-local or .local host (also an IPv4 address written as IPv6, or with a trailing dot). */
function privateHost(url: string): boolean {
  let host: string;
  try { host = new URL(url).hostname.toLowerCase().replace(/^\[|\]$/g, '').replace(/\.+$/, ''); } catch { return false; }
  if (host.startsWith('::ffff:')) return true;
  return isPrivateAddress(`http://${host.includes(':') ? `[${host}]` : host}/`);
}

/** Why JARVIS will not send Obscura to `raw`, or undefined. */
function addressProblem(raw: string): string | undefined {
  let url: URL;
  try { url = new URL(raw); } catch { return `"${raw.slice(0, 80)}" is not a web address.`; }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') return `Obscura opens only http and https addresses, not ${url.protocol} ones.`;
  const problem = urlProblem(raw);
  if (problem) return problem;
  if (privateHost(raw)) return `${url.host} is a local or private network address; Obscura does not open those for JARVIS.`;
  return undefined;
}

// ── Calls ────────────────────────────────────────────────────────────────────

function textOf(r: ObscuraCallResult): string {
  return (r.content ?? []).filter((c) => c.type === 'text').map((c) => c.text ?? '').join('\n');
}

function cut(text: string): string {
  return text.length <= TEXT_LIMIT ? text : `${text.slice(0, TEXT_LIMIT)}\n[cut: ${text.length - TEXT_LIMIT} more characters]`;
}

function fromCall(tool: string, r: ObscuraCallResult): ObscuraResult {
  const text = cut(textOf(r));
  const images = (r.content ?? []).filter((c) => c.type === 'image' && typeof c.data === 'string' && typeof c.mimeType === 'string')
    .filter((c) => c.data!.length <= IMAGE_LIMIT).map((c) => ({ data: c.data!, mimeType: c.mimeType! }));
  if (r.isError) return result(tool, 'failed', text.replace(/^Error:\s*/, '') || 'Obscura reported an error.');
  return result(tool, 'done', text, images.length ? { images } : {});
}

function fromError(tool: string, err: unknown): ObscuraResult {
  if (err instanceof ObscuraError) return result(tool, err.outcomeUnknown ? 'unknown' : 'failed', err.message);
  throw err;
}

interface Snapshot { url: string; title: string; hasText: boolean }
function parseSnapshot(text: string): Snapshot {
  const url = /^URL: (.*)$/m.exec(text)?.[1]?.trim() ?? '';
  const title = /^Title: (.*)$/m.exec(text)?.[1]?.trim() ?? '';
  const body = text.split(/\r?\n\r?\n/).slice(1).join('\n').trim();
  return { url, title, hasText: body.length > 0 };
}

/** The same page: the same address, ignoring the fragment, a trailing slash and the host's case. */
function samePage(a: string, b: string): boolean {
  const norm = (s: string) => {
    try {
      const u = new URL(s);
      u.hash = '';
      const path = u.pathname.length > 1 ? u.pathname.replace(/\/+$/, '') : u.pathname;
      return `${u.protocol}//${u.host}${path}${u.search}`;
    } catch { return s; }
  };
  return norm(a) === norm(b);
}

const DEADLINE = /navigation exceeded \d+\s*ms deadline/i;

/** A call that moves the page: what it showed afterwards decides the outcome (section D of the Phase D plan). */
async function moved(turn: ObscuraTurn, tool: AllowedTool, args: Record<string, unknown>, requested: string | undefined): Promise<ObscuraResult> {
  const did = requested ? `open ${requested}` : tool.name.replace('obscura_', '');
  let reply: ObscuraCallResult | undefined;
  let gaveUpWaiting = false;
  try {
    reply = await turn.call(tool.obscura, args);
  } catch (err) {
    if (err instanceof ObscuraError && err.kind === 'timeout') gaveUpWaiting = true;
    else return fromError(tool.name, err);
  }
  const deadline = !!reply?.isError && DEADLINE.test(textOf(reply));
  if (reply?.isError && !deadline) return fromCall(tool.name, reply);

  // Where the page is now: read once (never a second navigation).
  let shown: Snapshot;
  try {
    const snap = await turn.call('browser_snapshot', { max_chars: 200 });
    if (snap.isError) throw new Error(textOf(snap));
    shown = parseSnapshot(textOf(snap));
  } catch (err) {
    const why = err instanceof Error ? err.message.replace(`${OUTCOME_UNKNOWN_MARK}: `, '') : String(err);
    return result(tool.name, 'unknown', `${OUTCOME_UNKNOWN_MARK}: Obscura was asked to ${did}, but the page could not be read afterwards (${why.slice(0, 160)}), so JARVIS does not know whether it opened. It was not tried again.`);
  }
  const page = { url: shown.url, title: shown.title };
  if (shown.url && privateHost(shown.url)) {
    await turn.call('browser_close', {}).catch(() => undefined);
    return result(tool.name, 'failed', `The page ended on a local network address (${shown.url.slice(0, 120)}); JARVIS closed it.`, { page });
  }
  const showsPage = !!shown.url && shown.url !== 'about:blank' && (shown.hasText || !!shown.title);
  const isRequested = requested ? samePage(shown.url, requested) : showsPage;
  if (!deadline && !gaveUpWaiting) {
    const evidence = requested && !samePage(shown.url, requested) ? `the site sent it on to ${shown.url}` : `the page shows ${shown.url}`;
    return result(tool.name, 'done', textOf(reply!), { evidence, page });
  }
  if (isRequested && showsPage) {
    return result(tool.name, 'loaded', textOf(reply ?? {}), { page, evidence: `the page ${shown.url} loaded; some of its resources did not finish within 30 s` });
  }
  if (deadline) {
    return result(tool.name, 'failed', `The page did not open: Obscura gave up after 30 s, and it shows ${shown.url || 'no page'}.`, { page });
  }
  return result(tool.name, 'unknown', `${OUTCOME_UNKNOWN_MARK}: Obscura did not answer while it was asked to ${did}; the page may still open. It was not tried again.`, { page });
}

/** Calls one allowed Obscura tool, by its JARVIS name. Refusals and failures are results, not exceptions. */
export async function callObscuraTool(name: string, args: Record<string, unknown> = {}, sup: ObscuraSupervisor = obscuraSupervisor): Promise<ObscuraResult> {
  const unavailable = notAvailable(name);
  if (unavailable) return result(name, 'refused', unavailable);
  const tool = OBSCURA_ALLOWED.find((t) => t.name === name)!;
  const problem = inputProblem(tool, args);
  if (problem) return result(name, 'refused', `${name}: ${problem}. Nothing was sent to Obscura.`);
  const url = typeof args['url'] === 'string' ? args['url'] : undefined;
  if (url !== undefined) {
    const bad = addressProblem(url);
    if (bad) return result(name, 'refused', `${bad} Nothing was sent to Obscura.`);
  }
  try {
    return await sup.exclusive(async (turn) => {
      const theirs = turn.tools.find((t) => t.name === tool.obscura);
      if (!theirs || !sameSchema(theirs.inputSchema, tool.schema)) {
        return result(name, 'refused', `${name} is not used: Obscura's ${tool.obscura} ${theirs ? 'changed since v0.2.9 (its inputs differ)' : 'is not in its tool list'}, so JARVIS waits for a review. Nothing was sent to Obscura.`);
      }
      const movesPage = tool.kind === 'navigate' && tool.name !== 'obscura_close' || (tool.name === 'obscura_tab_new' && url !== undefined);
      if (movesPage) return moved(turn, tool, args, url);
      try {
        return fromCall(name, await turn.call(tool.obscura, args));
      } catch (err) {
        return fromError(name, err);
      }
    });
  } catch (err) {
    return fromError(name, err);
  }
}

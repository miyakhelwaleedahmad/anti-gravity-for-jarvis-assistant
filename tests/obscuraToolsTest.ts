/**
 * tests/obscuraToolsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase D: the Obscura allow-list adapter (control/obscura/obscuraTools.ts),
 * with the stand-in `obscura mcp` (tests/fixtures/fakeObscuraMcp.mjs).
 *
 *  1. The list: exactly the 22 approved tools, each `obscura_…`, each with the
 *     v0.2.9 schema; none of the disabled or deferred ones.
 *  2. Refusals before anything reaches Obscura: JavaScript, cookies, storage,
 *     web_search, the deferred tools, unknown names, a tool whose schema
 *     changed, unknown or wrong inputs, values over JARVIS's limits.
 *  3. Private and local addresses (and non-web ones) are refused; a page that
 *     ends on one is closed.
 *  4. Navigation outcome: done; a 30 s deadline with the page loaded is
 *     "loaded"; without it, "failed"; when the page cannot be read, "unknown";
 *     never sent twice.
 *  5. Results: images passed through, long text cut, Obscura's errors said.
 *  6. Inherited names (constructor, toString, __proto__, hasOwnProperty) are
 *     unknown inputs like any other: refused, nothing sent (review issue 1).
 *  7. Screenshots stay under the MCP message limit (10 MiB): a size whose
 *     largest possible PNG would not fit is refused; with no size, the default
 *     is sent explicitly; a reply over the limit is an honest unknown outcome
 *     and the next call works (review issue 2).
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const here = path.dirname(fileURLToPath(import.meta.url));
const FAKE = path.join(here, 'fixtures', 'fakeObscuraMcp.mjs');
const FIXTURE = JSON.parse(fs.readFileSync(path.join(here, 'fixtures', 'obscura-v0.2.9-tools.json'), 'utf8')).tools as any[];
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-obscura-tools-'));
process.env['JARVIS_WORKSPACE_ROOT'] = work;
process.env['JARVIS_DATA_ROOT'] = work;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const control = path.join(work, 'control.json');
const set = (c: Record<string, unknown>) => fs.writeFileSync(control, JSON.stringify(c));
set({});
const msgs = (): any[] => {
  try {
    return fs.readFileSync(`${control}.log`, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l))
      .filter((e) => e.type === 'msg').map((e) => e.msg);
  } catch { return []; }
};
const calls = () => msgs().filter((m) => m.method === 'tools/call').map((m) => m.params.name as string);
const clearLog = () => fs.rmSync(`${control}.log`, { force: true });

const { ObscuraSupervisor } = await import('../control/obscura/obscuraSupervisor.js');
const { OBSCURA_ALLOWED, OBSCURA_DISABLED, OBSCURA_DEFERRED, obscuraTools, callObscuraTool } = await import('../control/obscura/obscuraTools.js');
const { OUTCOME_UNKNOWN_MARK } = await import('../core/outcomeUnknown.js');
// This test makes Obscura crash, time out and overflow on purpose; since review
// issue 5 a timeout counts toward the stop limit too, so the limit here is
// raised: the limit itself is tested in tests/obscuraSupervisorTest.ts.
const sup = new ObscuraSupervisor({ command: () => ({ command: process.execPath, args: [FAKE, control, 'mcp'] }), callTimeoutMs: 1_500, crashLimit: 10 });
const call = (name: string, args: Record<string, unknown> = {}) => callObscuraTool(name, args, sup);

const APPROVED = [
  'obscura_navigate', 'obscura_back', 'obscura_forward', 'obscura_reload', 'obscura_close',
  'obscura_snapshot', 'obscura_markdown', 'obscura_links', 'obscura_interactive_elements', 'obscura_detect_forms',
  'obscura_get_attribute', 'obscura_count', 'obscura_extract', 'obscura_search',
  'obscura_wait_for', 'obscura_wait_for_text', 'obscura_scroll', 'obscura_screenshot',
  'obscura_tab_new', 'obscura_tab_list', 'obscura_tab_switch', 'obscura_tab_close',
];
const DISABLED = ['browser_evaluate', 'browser_wait_for_function', 'browser_get_cookies', 'browser_set_cookie', 'browser_clear_cookies', 'browser_storage_state', 'browser_set_storage_state', 'web_search'];
const DEFERRED = ['browser_click', 'browser_fill', 'browser_type', 'browser_press_key', 'browser_select_option', 'browser_fill_form', 'browser_network_requests', 'browser_console_messages', 'browser_pdf'];

try {
  // ── 1. The list ─────────────────────────────────────────────────────────────
  console.log('\n--- 1. The allow-list ---');
  const names = OBSCURA_ALLOWED.map((t: any) => t.name);
  ok('exactly the 22 approved tools', names.length === 22 && JSON.stringify([...names].sort()) === JSON.stringify([...APPROVED].sort()), names.join(', '));
  ok('each named obscura_ + the Obscura name without browser_', OBSCURA_ALLOWED.every((t: any) => t.name === `obscura_${t.obscura.replace(/^browser_/, '')}`));
  const drift = OBSCURA_ALLOWED.filter((t: any) => JSON.stringify(t.schema) !== JSON.stringify(FIXTURE.find((f) => f.name === t.obscura)?.inputSchema));
  ok('each schema is the v0.2.9 one, exactly', drift.length === 0, drift.map((t: any) => t.name).join(', '));
  ok('the disabled list is JavaScript, cookies, storage and web_search', JSON.stringify([...OBSCURA_DISABLED].sort()) === JSON.stringify([...DISABLED].sort()), OBSCURA_DISABLED.join(', '));
  ok('the deferred list is the 9 left for Phase E', JSON.stringify([...OBSCURA_DEFERRED].sort()) === JSON.stringify([...DEFERRED].sort()));
  ok('22 + 7 disabled + 9 deferred = the 38 tools Obscura lists', OBSCURA_ALLOWED.length + OBSCURA_DISABLED.filter((d: string) => d !== 'web_search').length + OBSCURA_DEFERRED.length === FIXTURE.length
    && FIXTURE.every((f) => [...OBSCURA_ALLOWED.map((t: any) => t.obscura), ...OBSCURA_DISABLED, ...OBSCURA_DEFERRED].includes(f.name)));
  const offered = await obscuraTools(sup);
  ok('offered: the 22, as Obscura lists them all', offered.length === 22 && offered.every((t: any) => APPROVED.includes(t.name)), offered.map((t: any) => t.name).join(', '));

  // ── 2. Refusals before reaching Obscura ─────────────────────────────────────
  console.log('\n--- 2. Refused before reaching Obscura ---');
  clearLog();
  for (const raw of [...DISABLED, ...DEFERRED]) {
    for (const name of [raw, `obscura_${raw.replace(/^browser_/, '')}`]) {
      const r = await call(name, raw === 'web_search' ? { query: 'x' } : { expression: '1', selector: 'a', name: 'n', value: 'v', domain: 'd', state: {} });
      ok(`"${name}": refused`, !r.ok && r.outcome === 'refused', r.text.slice(0, 120));
    }
  }
  ok('…none of them reached Obscura', calls().length === 0, calls().join(', '));
  for (const name of ['obscura_teleport', 'browser_teleport', 'navigate', '']) {
    const r = await call(name);
    ok(`unknown name "${name}": refused`, !r.ok && r.outcome === 'refused');
  }
  // Obscura lists its tools once per start; a different list means a different Obscura, so restart it.
  set({ extraTool: true });
  await sup.stop();
  const withExtra = await obscuraTools(sup);
  ok('a tool Obscura adds (not on the list) is not offered', !withExtra.some((t: any) => /teleport/.test(t.name)) && withExtra.length === 22);
  set({ driftTool: 'browser_count' });
  await sup.stop();
  const withDrift = await obscuraTools(sup);
  ok('a tool whose schema changed is not offered', !withDrift.some((t: any) => t.name === 'obscura_count') && withDrift.length === 21, `${withDrift.length}`);
  clearLog();
  const drifted = await call('obscura_count', { selector: 'a' });
  ok('…and is refused when called', !drifted.ok && drifted.outcome === 'refused' && /changed/i.test(drifted.text) && calls().length === 0, drifted.text);
  set({});
  await sup.stop();
  clearLog();
  const bad: Array<[string, Record<string, unknown>, RegExp]> = [
    ['obscura_count', {}, /selector/],
    ['obscura_count', { selector: 5 }, /selector/],
    ['obscura_count', { selector: 'a', extra: 1 }, /extra/],
    ['obscura_snapshot', { max_chars: 50_000 }, /max_chars/],
    ['obscura_snapshot', { max_chars: -1 }, /max_chars/],
    ['obscura_screenshot', { width: 5_000 }, /width/],
    ['obscura_wait_for', { selector: 'a', timeout: 60 }, /timeout/],
    ['obscura_wait_for_text', { text: 'x', timeout: 31 }, /timeout/],
    ['obscura_links', { limit: 10_000 }, /limit/],
    ['obscura_scroll', { direction: 'sideways' }, /direction/],
    ['obscura_navigate', { url: 'https://example.com', waitUntil: 'never' }, /waitUntil/],
    ['obscura_extract', { schema: { a: 5 } }, /schema/],
    ['obscura_extract', { schema: Object.fromEntries(Array.from({ length: 51 }, (_, i) => [`f${i}`, 'p'])) }, /schema/],
    ['obscura_get_attribute', { attribute: 'href' }, /ref|selector/],
  ];
  for (const [name, args, why] of bad) {
    const r = await call(name, args);
    ok(`${name} ${JSON.stringify(args).slice(0, 60)}: refused`, !r.ok && r.outcome === 'refused' && why.test(r.text), r.text.slice(0, 140));
  }
  ok('…none reached Obscura', calls().length === 0, calls().join(', '));

  // ── 3. Addresses ────────────────────────────────────────────────────────────
  console.log('\n--- 3. Private, local and non-web addresses ---');
  clearLog();
  const addresses = ['http://127.0.0.1:8000/docs', 'http://localhost:3000', 'http://10.0.0.5/', 'http://192.168.1.1/', 'http://172.20.0.1/',
    'http://[::1]/', 'http://[::ffff:127.0.0.1]/', 'http://169.254.169.254/latest', 'http://router.local/', 'file:///C:/Windows/win.ini',
    'ftp://example.com/', 'javascript:alert(1)', 'https://user:pass@example.com/'];
  for (const url of addresses) {
    const r = await call('obscura_navigate', { url });
    ok(`navigate ${url}: refused`, !r.ok && r.outcome === 'refused', r.text.slice(0, 120));
  }
  for (const url of ['http://192.168.1.1/', 'file:///etc/passwd']) {
    const r = await call('obscura_tab_new', { url });
    ok(`new tab ${url}: refused`, !r.ok && r.outcome === 'refused', r.text.slice(0, 120));
  }
  ok('…none reached Obscura', calls().length === 0, calls().join(', '));
  set({ tools: { browser_navigate: 'redirect:http://192.168.1.1/admin' } });
  clearLog();
  const landed = await call('obscura_navigate', { url: 'https://example.com/go' });
  ok('a page that ends on a local network address: failed, and the page is closed', !landed.ok && landed.outcome === 'failed' && /local network|private/i.test(landed.text) && calls().includes('browser_close'), `${landed.text} | ${calls().join(', ')}`);
  set({ tools: { browser_back: 'redirect:http://10.1.2.3/' } });
  clearLog();
  const back = await call('obscura_back');
  ok('going back onto a local network address: failed, and the page is closed', !back.ok && back.outcome === 'failed' && calls().includes('browser_close'), `${back.text} | ${calls().join(', ')}`);

  // ── 4. Navigation outcome ───────────────────────────────────────────────────
  console.log('\n--- 4. Navigation outcome ---');
  set({});
  clearLog();
  const done = await call('obscura_navigate', { url: 'https://example.com/' });
  ok('navigate: done and checked (the page shows the address)', done.ok && done.outcome === 'done' && /example\.com/.test(done.evidence ?? ''), `${done.outcome} ${done.evidence}`);
  ok('…sent once, then read once', JSON.stringify(calls()) === '["browser_navigate","browser_snapshot"]', calls().join(', '));

  set({ tools: { browser_navigate: 'deadline' } });
  clearLog();
  const slow = await call('obscura_navigate', { url: 'https://en.wikipedia.org/wiki/Web_browser' });
  ok('30 s deadline, page loaded: "loaded", not failed', slow.ok && slow.outcome === 'loaded' && /did not finish within 30/i.test(slow.evidence ?? ''), `${slow.outcome} ${slow.evidence}`);
  ok('…navigation sent once', calls().filter((c) => c === 'browser_navigate').length === 1, calls().join(', '));

  set({});
  await call('obscura_close');
  set({ tools: { browser_navigate: 'deadline-blank' } });
  clearLog();
  const blank = await call('obscura_navigate', { url: 'https://example.org/slow' });
  ok('30 s deadline, page not there: "failed"', !blank.ok && blank.outcome === 'failed' && /did not open/i.test(blank.text), `${blank.outcome} ${blank.text}`);
  ok('…navigation sent once', calls().filter((c) => c === 'browser_navigate').length === 1);

  set({ tools: { browser_navigate: 'deadline', browser_snapshot: 'crash' } });
  clearLog();
  const unknown = await call('obscura_navigate', { url: 'https://example.net/' });
  ok('30 s deadline and the page cannot be read: unknown outcome', !unknown.ok && unknown.outcome === 'unknown' && unknown.text.includes(OUTCOME_UNKNOWN_MARK), `${unknown.outcome} ${unknown.text.slice(0, 160)}`);
  ok('…navigation sent once, never again', calls().filter((c) => c === 'browser_navigate').length === 1, calls().join(', '));

  set({ tools: { browser_navigate: 'hang' } });
  clearLog();
  const hung = await call('obscura_navigate', { url: 'https://example.com/hang' });
  ok('no answer at all: unknown outcome, not failed', !hung.ok && hung.outcome === 'unknown' && hung.text.includes(OUTCOME_UNKNOWN_MARK), `${hung.outcome} ${hung.text.slice(0, 160)}`);
  ok('…navigation sent once', calls().filter((c) => c === 'browser_navigate').length === 1, calls().join(', '));
  ok('…the text says JARVIS stopped Obscura, and no page check is sent to the stopped Obscura (review issue 5)', /stopped it/.test(hung.text) && !calls().includes('browser_snapshot'), `${hung.text.slice(0, 160)} | ${calls().join(', ')}`);

  set({ tools: { browser_navigate: 'redirect:https://www.example.com/home' } });
  const moved = await call('obscura_navigate', { url: 'https://example.com/' });
  ok('a page that sends JARVIS on: done, saying where it ended', moved.ok && moved.outcome === 'done' && /www\.example\.com\/home/.test(moved.evidence ?? ''), moved.evidence);

  // ── 5. Results ──────────────────────────────────────────────────────────────
  console.log('\n--- 5. Results ---');
  set({});
  const shot = await call('obscura_screenshot', { width: 800, height: 600 });
  ok('screenshot: the image is passed through', shot.ok && shot.images?.[0]?.mimeType === 'image/png' && !!shot.images?.[0]?.data);
  set({ markdownChars: 120_000 });
  const long = await call('obscura_markdown', { max_chars: 20_000 });
  ok('very long text is cut, and says so', long.ok && long.text.length <= 50_200 && /cut/i.test(long.text), `${long.text.length} characters`);
  set({ tools: { browser_count: 'error:no such selector' } });
  const err = await call('obscura_count', { selector: 'a' });
  ok('Obscura\'s own error: failed, with its words', !err.ok && err.outcome === 'failed' && /no such selector/.test(err.text), err.text);
  set({});
  const fine = await call('obscura_count', { selector: 'a' });
  ok('a plain read: done', fine.ok && fine.outcome === 'done', fine.text.slice(0, 80));

  // ── 6. Inherited names are unknown inputs ───────────────────────────────────
  console.log('\n--- 6. Inherited names (review issue 1) ---');
  clearLog();
  const inherited: Array<[string, Record<string, unknown>]> = [
    ['constructor', { selector: 'a', constructor: 'x' }],
    ['toString', { selector: 'a', toString: 'x' }],
    ['hasOwnProperty', { selector: 'a', hasOwnProperty: 'x' }],
    ['__proto__', JSON.parse('{"selector":"a","__proto__":{"url":"http://192.168.1.1/"}}')],
    ['an ordinary unknown name', { selector: 'a', bogus: 1 }],
  ];
  for (const [label, args] of inherited) {
    const r = await call('obscura_count', args);
    ok(`"${label}" as an input: refused`, !r.ok && r.outcome === 'refused' && /not one of its inputs/.test(r.text), r.text.slice(0, 120));
  }
  const navProto = await call('obscura_navigate', JSON.parse('{"url":"https://example.com/","__proto__":{"waitUntil":"load"}}'));
  ok('"__proto__" next to a valid address: refused too', !navProto.ok && navProto.outcome === 'refused', navProto.text.slice(0, 120));
  ok('…none reached Obscura', calls().length === 0, calls().join(', '));

  // ── 7. Screenshots and the message limit ────────────────────────────────────
  console.log('\n--- 7. Screenshots and the 10 MiB message limit (review issue 2) ---');
  const { OBSCURA_LIMITS } = await import('../control/obscura/obscuraConfig.js');
  const px = OBSCURA_LIMITS.screenshotMaxPixels;
  ok('the message limit is the SDK\'s default, 10 MiB (not raised)', OBSCURA_LIMITS.messageBytes === 10 * 1024 * 1024, String(OBSCURA_LIMITS.messageBytes));
  ok('the pixel budget fits the largest possible PNG (4 bytes a pixel, base64) in one message', px > 0 && 4 * Math.ceil((4 * px) / 3) + 64 * 1024 <= OBSCURA_LIMITS.messageBytes, `${px} pixels`);
  ok('…and covers Obscura\'s default 1280 x 720', px >= 1280 * 720);
  set({});
  clearLog();
  for (const [w, h] of [[1920, 1080], [3840, 3840], [3840, 600]]) {
    const r = await call('obscura_screenshot', { width: w, height: h });
    ok(`${w} x ${h}: refused (it could exceed the message limit)`, !r.ok && r.outcome === 'refused' && /pixels/.test(r.text), r.text.slice(0, 140));
  }
  ok('…none reached Obscura', calls().length === 0, calls().join(', '));
  const lastShotArgs = () => msgs().filter((m) => m.method === 'tools/call' && m.params.name === 'browser_screenshot').pop()?.params.arguments;
  await call('obscura_screenshot', {});
  ok('no size given: the default 1280 x 720 is sent explicitly', JSON.stringify(lastShotArgs()) === '{"width":1280,"height":720}', JSON.stringify(lastShotArgs()));
  await call('obscura_screenshot', { width: 800 });
  ok('only a width given: the default height is sent', JSON.stringify(lastShotArgs()) === '{"width":800,"height":720}', JSON.stringify(lastShotArgs()));
  const big = Math.floor(Math.sqrt(px));
  set({ tools: { browser_screenshot: 'worst' } });
  const pidBefore = sup.pid();
  const largest = await call('obscura_screenshot', { width: big, height: big });
  ok(`the largest allowed size (${big} x ${big}) with the largest possible PNG: arrives whole`, largest.ok && (largest.images?.[0]?.data.length ?? 0) > 9_000_000, `${largest.images?.[0]?.data.length ?? 0} characters`);
  ok('…on the same connection (Obscura not restarted)', sup.pid() === pidBefore && sup.running(), `${pidBefore} -> ${sup.pid()}`);
  set({ tools: { browser_screenshot: `bytes:${11 * 1024 * 1024}` } });
  const over = await call('obscura_screenshot', { width: 800, height: 600 });
  ok('a reply over the limit anyway: an honest unknown outcome, not a hang', !over.ok && over.outcome === 'unknown', `${over.outcome} ${over.text.slice(0, 140)}`);
  set({});
  const after = await call('obscura_count', { selector: 'a' });
  ok('…and the next call works (Obscura started again)', after.ok, after.text.slice(0, 80));
  // ── Review issue 8: an image too large to keep is said, not dropped silently ──
  {
    const fixtureTools = JSON.parse(fs.readFileSync(path.join(here, 'fixtures', 'obscura-v0.2.9-tools.json'), 'utf8')).tools;
    const big = 'A'.repeat(OBSCURA_LIMITS.messageBytes + 1);
    const stub = { exclusive: async (fn: (turn: any) => Promise<unknown>) => fn({ tools: fixtureTools, call: async () => ({ content: [{ type: 'image', data: big, mimeType: 'image/png' }] }) }) } as any;
    const r = await callObscuraTool('obscura_screenshot', { width: 800, height: 600 }, stub);
    ok('8. an image over the limit: not kept, and the result says so', r.ok && !(r.images?.length) && (r as any).imagesDropped === 1 && /too large/i.test(r.text), `${(r as any).imagesDropped} ${r.text.slice(0, 160)}`);
  }
} catch (err) {
  ok('the test ran to the end', false, String((err as Error)?.stack ?? err).slice(0, 500));
} finally {
  await sup.stop().catch(() => undefined);
}

console.log(`\n${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);

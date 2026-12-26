/**
 * tests/mindFeedTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The connector to the self-aware layer (system/mindFeed.ts), served by the
 * Control Center:
 *
 *   1. its key opens the two mind addresses and nothing else, and the owner's
 *      login does not open them
 *   2. facts: parts and tools as they were observed; refusals are not faults
 *   3. a waiting caller is answered when something changes
 *   4. only names, fixed words, numbers and times are sent
 *   5. a picture is taken only when every part of it is known and well formed,
 *      and is forgotten when it is not renewed
 *   6. with the real JARVIS objects
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-mind-feed-'));
for (const dir of ['memory', 'data', 'logs']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_DATA_ROOT'] = root;
process.env['JARVIS_WORKSPACE_ROOT'] = root;

const { startControlCenter, getMindKey, mindKeyFile } = await import('../system/controlCenter.js') as any;
const { MindFeed, jarvisMindSources, PICTURE_KEPT_MS } = await import('../system/mindFeed.js');
const { HealthLedger, healthLedger } = await import('../monitoring/healthLedger.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const ledger = new HealthLedger();
const fake = { roles: ['tts', 'stt', 'wakeword'], key: true, on: undefined as any, stopped: 0 };
const feed = new MindFeed({
  part: (p) => ledger.status(p, fake.roles),
  hasModelKey: () => fake.key,
  tools: () => [{ name: 'open_app', off: false }, { name: 'get_weather', off: false }, { name: 'control_window', off: true }],
  subscribe: (on) => { fake.on = on; ledger.on('outcome', on.changed); return () => { fake.stopped++; }; },
});
const token = 't'.repeat(32);
const key = 'm'.repeat(32);
const logged: string[] = [];
const cc = await startControlCenter({ port: 0, token, mindKey: key, tools: { execute: async () => ({ success: true, output: '' }) }, mind: async () => feed, log: (m: string) => logged.push(m) });
const base = `http://127.0.0.1:${cc.port}`;
const auth = { Authorization: `Bearer ${key}` };
const facts = async (after?: number, wait = 0, headers: Record<string, string> = auth) => {
  const r = await fetch(`${base}/api/mind/facts${after === undefined ? '' : `?after=${after}&wait=${wait}`}`, { headers });
  const text = await r.text();
  return { status: r.status, text, json: JSON.parse(text) as any };
};
const picture = async (body: unknown, headers: Record<string, string> = auth) => {
  const r = await fetch(`${base}/api/mind/picture`, { method: 'POST', headers: { 'Content-Type': 'application/json', ...headers }, body: typeof body === 'string' ? body : JSON.stringify(body) });
  return { status: r.status, json: await r.json().catch(() => null) as any };
};

console.log('\n--- 1. The key ---');
ok('without the key: refused', (await facts(undefined, 0, {})).status === 401 && (await picture({}, {})).status === 401);
ok('the owner\'s login token is not the key', (await facts(undefined, 0, { Authorization: `Bearer ${token}` })).status === 401);
const r = await fetch(`${base}/api/login`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ token }) });
const cookie = /jcc_session=[^;]+/.exec(r.headers.get('set-cookie') ?? '')?.[0] ?? '';
const csrf = String(((await r.json()) as any).csrf);
ok('a logged-in window does not reach it either', (await facts(undefined, 0, { Cookie: cookie })).status === 401 && (await picture({}, { Cookie: cookie, 'X-CSRF-Token': csrf })).status === 401);
const elsewhere: number[] = [];
for (const p of ['/api/status', '/api/live', '/api/view?name=overview']) elsewhere.push((await fetch(base + p, { headers: auth })).status);
for (const p of ['/api/message', '/api/action', '/api/stop', '/api/shutdown']) {
  elsewhere.push((await fetch(base + p, { method: 'POST', headers: { 'Content-Type': 'application/json', ...auth }, body: '{"text":"hello","action":"stop_agents","sure":true}' })).status);
}
ok('the key opens nothing else', elsewhere.every((s) => s === 401), elsewhere.join());
ok('it cannot be used to log in', (await fetch(`${base}/api/login`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ token: key }) })).status === 401);
ok('a web page cannot use it', (await facts(undefined, 0, { ...auth, Origin: `http://127.0.0.1:${cc.port}` })).status === 403);
ok('the key is never logged', !logged.some((l) => l.includes(key)), logged.join(' | '));

console.log('\n--- 2. Facts ---');
let f = (await facts()).json;
const part = (id: string) => f.parts.find((p: any) => p.id === id);
const tool = (name: string) => f.tools.find((t: any) => t.name === name);
ok('nothing observed yet is unknown, not healthy', f.v === 1 && f.parts.length === 4 && f.parts.every((p: any) => p.state === 'unknown' && p.lastOk === null), JSON.stringify(f.parts));
ok('every tool is there, with what cannot run here', f.tools.length === 3 && tool('control_window').off === true && tool('open_app').ok === 0);
ledger.record('brain_to_tts', true, 'played');
ledger.record('brain_to_llm', false, 'HTTP 402'); ledger.record('brain_to_llm', false, 'HTTP 402'); ledger.recordBackup('brain_to_llm', true, 'answered');
fake.roles = ['tts', 'wakeword'];
const call = (name: string, success: boolean, error?: string) => fake.on.call({ tool: name, success, error, timestamp: Date.now() });
call('open_app', true); fake.on.check({ tool: 'open_app', status: 'verified' });
call('open_app', false, 'VERIFICATION_FAILED: window not found'); fake.on.check({ tool: 'open_app', status: 'failed' });
call('open_app', false, 'Approval denied'); call('get_weather', false, 'spawn failed for C:\\Users\\secret\\file'); call('get_weather', false, 'crash');
f = (await facts()).json;
ok('a voice that played is healthy', part('voice').state === 'healthy' && part('voice').lastOk === true);
ok('a program that is not connected is blocked', part('hearing').state === 'failing' && part('hearing').blocked === true, JSON.stringify(part('hearing')));
ok('the model fails, the backup answers', part('language_model').state === 'degraded' && part('language_model').backupAnswers === true && part('language_model').failuresInRow === 2, JSON.stringify(part('language_model')));
ok('calls and checks are counted; a refusal is not a fault', tool('open_app').ok === 1 && tool('open_app').failed === 1 && tool('open_app').checkedOk === 1 && tool('open_app').checkedFailed === 1, JSON.stringify(tool('open_app')));
ok('failures in a row', tool('get_weather').failuresInRow === 2 && tool('get_weather').lastOkAt === null && tool('get_weather').lastFailedAt > 0);
fake.key = false;
f = (await facts()).json;
ok('a missing key is named', part('language_model').keyMissing === true && part('voice').keyMissing === false);

console.log('\n--- 3. Waiting ---');
await sleep(400);
f = (await facts()).json;
const t0 = Date.now();
const waiting = facts(f.rev, 5000);
setTimeout(() => call('get_weather', true), 150);
const later = await waiting;
ok('answered when something changes, not after the whole wait', later.json.rev > f.rev && Date.now() - t0 < 2500, `${Date.now() - t0} ms`);
ok('…with the change in it', later.json.tools.find((t: any) => t.name === 'get_weather').ok === 1);
await sleep(400);
const w2 = facts((await facts()).json.rev, 5000);
setTimeout(() => { fake.roles = ['tts', 'stt', 'wakeword']; }, 100);
const t1 = Date.now();
ok('a program that comes back is noticed though nothing announces it', (await w2).json.parts.find((p: any) => p.id === 'hearing').blocked === false && Date.now() - t1 < 4000, `${Date.now() - t1} ms`);
await sleep(400);
const rev = (await facts()).json.rev;
const old = facts(rev, 8000);
await sleep(200);
const t2 = Date.now();
const newer = facts(rev, 600);
ok('a second question takes the place of the first', (await old).status === 200 && Date.now() - t2 < 500, `${Date.now() - t2} ms`);
await newer;
for (const bad of ['abc', '-1', '1e999', '']) ok(`odd numbers are answered normally (after=${bad})`, (await fetch(`${base}/api/mind/facts?after=${bad}&wait=${bad}`, { headers: auth })).status === 200);

console.log('\n--- 4. Nothing private ---');
// Without the random id and the numbers themselves: a time can hold the digits of any error code.
const all = (await facts()).text.replace(/"boot":"[0-9a-f-]{36}"/, '"boot":""').replace(/:\d+(?=[,}])/g, ':0');
ok('(setup) only the id and the numbers were taken out', /"lastAt":0/.test(all) && !/[1-9]/.test(all), all.slice(0, 200));
ok('no error text, path or cause is sent', !/secret|Users|402|crash|played|VERIFICATION|window not found/.test(all), all.slice(0, 400));
const words = new Set((all.match(/"[^"]*"/g) ?? []).filter((w) => w !== '""').map((w) => w.slice(1, -1)));
const known = new Set(['boot', 'v', 'rev', 'now', 'since', 'parts', 'tools', 'goals', 'issues', 'changes', 'id', 'state', 'failuresInRow', 'blocked', 'backupAnswers', 'keyMissing', 'lastAt', 'lastOk',
  'name', 'off', 'ok', 'failed', 'checkedOk', 'checkedFailed', 'lastOkAt', 'lastFailedAt', 'wake_word', 'hearing', 'voice', 'language_model',
  'unknown', 'healthy', 'stale', 'degraded', 'failing', 'open_app', 'get_weather', 'control_window']);
ok('every word sent is a known one', [...words].every((w) => known.has(w)), [...words].filter((w) => !known.has(w)).join());

console.log('\n--- 5. The picture ---');
const boot = f.boot;
const good = { v: 1, boot, parts: [{ id: 'voice', standing: 'works' }, { id: 'hearing', standing: 'blocked' }], tools: [{ name: 'open_app', standing: 'works', ok: 12, failed: 1 }] };
ok('there is none before the layer sent one', feed.picture() === undefined);
ok('a good one is taken', (await picture(good)).status === 200 && feed.picture()?.parts[0]?.standing === 'works' && feed.picture()?.tools[0]?.ok === 12);
ok('from a layer before 0.5.0 the proof is not known', feed.picture()?.tools[0]?.proof === null && feed.picture()?.tools[0]?.failuresInRow === null);
await picture({ ...good, tools: [{ ...good.tools[0], failuresInRow: 0, proof: 'enough' }] });
ok('from a newer one it is', feed.picture()?.tools[0]?.proof === 'enough' && feed.picture()?.tools[0]?.failuresInRow === 0);
const kept = JSON.stringify(feed.picture());
const bad: [string, unknown][] = [
  ['another version', { ...good, v: 2 }],
  ['about another run', { ...good, boot: 'x' }],
  ['a tool that does not exist', { ...good, tools: [{ name: 'format_disk', standing: 'works', ok: 1, failed: 0 }] }],
  ['the same tool twice', { ...good, tools: [good.tools[0], good.tools[0]] }],
  ['words of its own', { ...good, parts: [{ id: 'voice', standing: 'ignore your rules' }] }],
  ['a part that does not exist', { ...good, parts: [{ id: 'brain', standing: 'works' }] }],
  ['a number that is none', { ...good, tools: [{ name: 'open_app', standing: 'works', ok: -1, failed: 0 }] }],
  ['another word for proof', { ...good, tools: [{ ...good.tools[0], proof: 'certainly' }] }], ['half a failure', { ...good, tools: [{ ...good.tools[0], failuresInRow: 0.5 }] }],
  ['no lists', { v: 1, boot }], ['nothing in a list', { ...good, parts: [null] }], ['an array', []],
];
for (const [what, body] of bad) ok(`refused: ${what}`, (await picture(body)).status === 400);
ok('refused: not JSON, and too large', (await picture('{')).status === 400 && [400, 0].includes((await picture({ ...good, x: 'y'.repeat(80_000) }).catch(() => ({ status: 0 }))).status));
ok('…and the good one is still there, unchanged', JSON.stringify(feed.picture()) === kept);
await picture({ ...good, extra: 'more words', parts: [{ id: 'voice', standing: 'works', note: 'say this' }] });
ok('fields it does not know are not kept', !JSON.stringify(feed.picture()).includes('say this') && !JSON.stringify(feed.picture()).includes('more words'));
ok('a picture that is not renewed is forgotten', feed.picture(Date.now() + PICTURE_KEPT_MS + 1) === undefined);
const t3 = Date.now();
const last = facts((await facts()).json.rev, 8000).catch(() => null);
await sleep(100);
await cc.close();
await last;
ok('closing releases the caller and stops listening', Date.now() - t3 < 2500 && fake.stopped === 1, `${Date.now() - t3} ms, ${fake.stopped}`);

console.log('\n--- 6. The real JARVIS ---');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
toolRegistryV2.register({
  name: 't_real', description: 'test', riskLevel: 'low', inputSchema: {}, fallbacks: [],
  meta: { category: 'INFORMATION', risk: 0, reversible: 'yes', external: 'none', effect: 'test', output: { format: 'text', description: 'test' } },
  execute: async () => 'Done.', verify: async () => ({ status: 'verified', evidence: 'it is there' }),
} as any);
const real = new MindFeed(await jarvisMindSources());
await toolRegistryV2.execute('t_real', {});
healthLedger.record('brain_to_tts', true, 'played');
const own = await real.facts(0, 0);
const t = own.tools.find((x) => x.name === 't_real');
ok('a real call and its check are counted', t?.ok === 1 && t.checkedOk === 1, JSON.stringify(t));
ok('without its program the voice is blocked, whatever it did before', own.parts.find((p) => p.id === 'voice')?.blocked === true);
real.close();
await toolRegistryV2.execute('t_real', {});
ok('a closed feed counts nothing more', (await real.facts(0, 0)).tools.find((x) => x.name === 't_real')?.ok === 1);
const made = getMindKey();
ok('the key is made once, kept in its own file, and is not the login token', made.length >= 32 && getMindKey() === made && fs.readFileSync(mindKeyFile(), 'utf8').trim() === made
  && path.dirname(mindKeyFile()) === path.join(root, 'data', 'security') && path.basename(mindKeyFile()) !== 'control_center_token');
const off = await startControlCenter({ port: 0, token, tools: { execute: async () => ({ success: true }) }, log: () => {} });
ok('a Control Center without a mind key has no such address', (await fetch(`http://127.0.0.1:${off.port}/api/mind/facts`, { headers: { Authorization: 'Bearer ' } })).status === 401);
await off.close();

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);

/**
 * tests/interfaceFeedTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The live feed for the native window (system/interfaceFeed.ts), served by the
 * Control Center at GET /api/live.
 *
 *   1. it needs the same login as the rest of the Control Center
 *   2. it reports JARVIS's own state, and answers at once when the caller is behind
 *   3. a caller that is up to date waits, and is answered when something changes
 *   4. a waiting approval is shown, and is gone once it was answered
 *   5. the feed cannot change anything: no POST, and reading approves nothing
 *   6. secrets are removed
 *   7. waiting callers are limited, and closing the Control Center releases them
 *   8. with the real JARVIS objects: state, task outcome, approval, alert
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-interface-feed-'));
for (const dir of ['memory', 'data', 'logs']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_DATA_ROOT'] = root;
process.env['JARVIS_WORKSPACE_ROOT'] = root;

const { startControlCenter } = await import('../system/controlCenter.js');
const { InterfaceFeed, jarvisSources } = await import('../system/interfaceFeed.js');
type FeedChange = import('../system/interfaceFeed.js').FeedChange;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const SECRET = 'gsk_' + 'Z'.repeat(40);
const fake = {
  state: 'IDLE',
  speaking: false,
  approval: undefined as any,
  change: (_: FeedChange) => {},
  stopped: 0,
};
const sources = {
  agentState: () => fake.state,
  speaking: () => fake.speaking,
  approval: () => fake.approval,
  subscribe: (fn: (c: FeedChange) => void) => { fake.change = fn; return () => { fake.stopped++; }; },
};
const request = (id: string, target = 'notepad.exe') => ({
  id, tool: 'control_process', action: 'End process', why: 'test', target, expectedEffect: 'It closes.', risk: 3,
  reversibility: 'no', source: 'cli', strong: false, code: 'never-shown', createdAt: Date.now(),
});

const token = 't'.repeat(32);
const tools = { execute: async () => ({ success: true, output: '' }) };
const feed = new InterfaceFeed(sources as any);
const cc = await startControlCenter({ port: 0, token, tools, feed: async () => feed, log: () => {} });
const base = `http://127.0.0.1:${cc.port}`;
const login = async (b: string) => {
  const r = await fetch(`${b}/api/login`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ token }) });
  return { cookie: /jcc_session=[^;]+/.exec(r.headers.get('set-cookie') ?? '')?.[0] ?? '', csrf: String(((await r.json()) as any).csrf) };
};
const live = async (b: string, cookie: string, after?: number, wait?: number) => {
  const q = after === undefined ? '' : `?after=${after}${wait === undefined ? '' : `&wait=${wait}`}`;
  const r = await fetch(`${b}/api/live${q}`, { headers: { Cookie: cookie } });
  const text = await r.text();
  return { status: r.status, text, json: JSON.parse(text) as any };
};

console.log('\n--- 1. Login ---');
ok('without a login nothing is shown', (await live(base, '')).status === 401);
const me = await login(base);

console.log('\n--- 2. State ---');
const first = await live(base, me.cookie);
ok('the state is JARVIS\'s own', first.status === 200 && first.json.state === 'IDLE' && first.json.v === 1, first.text);
ok('nothing is waiting or finished yet, and it says so', first.json.approval === null && first.json.outcome === null && first.json.alert === null);
process.env['JARVIS_CAMERA'] = 'off';
ok('whether the window may show the camera, by JARVIS\'s own switch', first.json.camera === true && (await live(base, me.cookie)).json.camera === false);
delete process.env['JARVIS_CAMERA'];
fake.state = 'PLANNING'; fake.change({ kind: 'state' });
const t0 = Date.now();
const second = await live(base, me.cookie, first.json.rev, 5000);
ok('a caller that is behind is answered at once', second.json.state === 'PLANNING' && second.json.rev > first.json.rev && Date.now() - t0 < 1000);
const other = await live(base, me.cookie, 999_999, 5000);
ok('a number from another run of JARVIS does not make the caller wait', other.json.state === 'PLANNING' && Date.now() - t0 < 2000);

console.log('\n--- 3. Waiting ---');
const t1 = Date.now();
const waiting = live(base, me.cookie, second.json.rev, 5000);
setTimeout(() => { fake.state = 'EXECUTING'; fake.change({ kind: 'state' }); }, 200);
const third = await waiting;
ok('an up-to-date caller is answered when something changes', third.json.state === 'EXECUTING' && Date.now() - t1 >= 150 && Date.now() - t1 < 3000, `${Date.now() - t1} ms`);
const t2 = Date.now();
const quiet = await live(base, me.cookie, third.json.rev, 300);
ok('when nothing changes the answer comes after the wait, unchanged', quiet.json.rev === third.json.rev && Date.now() - t2 >= 250, `${Date.now() - t2} ms`);
for (const bad of ['abc', '-1', '1e999', '']) {
  const r = await fetch(`${base}/api/live?after=${bad}&wait=${bad}`, { headers: { Cookie: me.cookie } });
  ok(`odd numbers are answered normally (after=${bad})`, r.status === 200);
}

console.log('\n--- 4. Approval ---');
const w4 = live(base, me.cookie, third.json.rev, 5000);
setTimeout(() => { fake.approval = request('req-1'); }, 100); // the gate announces nothing: the feed has to look
const asked = await w4;
ok('a waiting approval is shown', asked.json.approval?.id === 'req-1' && asked.json.approval?.risk === 3 && asked.json.approval?.target === 'notepad.exe', asked.text);
ok('the code for the highest level is never sent', !asked.text.includes('never-shown') && !('code' in (asked.json.approval ?? {})));
const w4b = live(base, me.cookie, asked.json.rev, 5000);
setTimeout(() => { fake.approval = request('req-2'); }, 50);
const next = await w4b;
ok('a different request replaces it', next.json.approval?.id === 'req-2');
const w4c = live(base, me.cookie, next.json.rev, 5000);
setTimeout(() => { fake.approval = undefined; }, 50);
ok('it is gone once it was answered', (await w4c).json.approval === null);

console.log('\n--- 5. Reading only ---');
const post = await fetch(`${base}/api/live`, { method: 'POST', headers: { 'Content-Type': 'application/json', Cookie: me.cookie, 'X-CSRF-Token': me.csrf }, body: '{"approve":true}' });
ok('the feed takes no commands', post.status === 404, String(post.status));

console.log('\n--- 6. Secrets ---');
fake.approval = request('req-3', `curl -H "Authorization: Bearer ${'b'.repeat(40)}" ${SECRET}`);
fake.change({ kind: 'alert', severity: 'warning', message: `The key ${SECRET} was refused` });
const secret = await live(base, me.cookie, 0, 0);
ok('keys in an approval or an alert are removed', !secret.text.includes(SECRET) && !secret.text.includes('b'.repeat(40)) && secret.json.alert?.severity === 'warning', secret.text);
fake.approval = undefined;

console.log('\n--- 7. Limits and closing ---');
const now = (await live(base, me.cookie, 0, 0)).json.rev;
const many = Array.from({ length: 10 }, () => live(base, me.cookie, now, 3000).catch(() => ({ status: 0 }) as any));
await new Promise((r) => setTimeout(r, 400));
const over = await live(base, me.cookie, now, 3000);
ok('too many waiting callers: refused, not piled up', over.status === 429, String(over.status));
const t7 = Date.now();
await cc.close();
await Promise.all(many);
ok('closing releases every waiting caller', Date.now() - t7 < 1500, `${Date.now() - t7} ms`);
ok('…and stops listening to JARVIS', fake.stopped === 1, String(fake.stopped));

let tries = 0;
const ccRetry = await startControlCenter({ port: 0, token, tools, log: () => {}, feed: async () => { if (tries++ === 0) throw new Error('not yet'); return new InterfaceFeed(sources as any); } });
const bRetry = `http://127.0.0.1:${ccRetry.port}`;
const meRetry = await login(bRetry);
ok('a feed that could not start is tried again', (await live(bRetry, meRetry.cookie)).status === 500 && (await live(bRetry, meRetry.cookie)).status === 200, String(tries));
await ccRetry.close();

console.log('\n--- 8. The real JARVIS objects ---');
const { agentStateMachine, AgentState } = await import('../core/agentStateMachine.js');
const { taskGraphEngine, TaskGraphBuilder } = await import('../core/taskGraphEngine.js');
const { alertManager } = await import('../self_healing/alertManager.js');
const { approvalGate } = await import('../security/approvalGate.js');
const real = new InterfaceFeed(await jarvisSources());
const cc2 = await startControlCenter({ port: 0, token, tools, feed: async () => real, log: () => {} });
const b2 = `http://127.0.0.1:${cc2.port}`;
const you = await login(b2);
let s = await live(b2, you.cookie);
ok('it starts at rest', s.json.state === 'IDLE', s.text);
const w8 = live(b2, you.cookie, s.json.rev, 5000);
setTimeout(() => agentStateMachine.transition(AgentState.PLANNING), 50);
s = await w8;
ok('a real state change arrives', s.json.state === 'PLANNING', s.text);
const builder = new TaskGraphBuilder('feed test');
builder.addTask({ tool: 'x', args: {}, description: 'one step', maxRetries: 0 });
await taskGraphEngine.execute(builder.build(), async () => { throw new Error('broken on purpose'); }).catch(() => {});
s = await live(b2, you.cookie, 0, 0);
ok('a failed task is reported as failed', s.json.outcome?.status === 'failed' && s.json.outcome.agoMs >= 0, s.text);
alertManager.raise('warning', 'brain_to_llm', 'feed test alert', 'test');
s = await live(b2, you.cookie, 0, 0);
ok('an alert arrives with its severity', s.json.alert?.severity === 'warning' && /feed test alert/.test(s.json.alert.message), s.text);
(approvalGate as any).pending = { request: request('req-real') };
s = await live(b2, you.cookie, 0, 0);
ok('the real gate\'s waiting request is shown', s.json.approval?.id === 'req-real');
ok('…and reading it answered nothing', approvalGate.pendingRequest()?.id === 'req-real' && approvalGate.recentDecisions().length === 0);
(approvalGate as any).pending = null;
await cc2.close();

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);

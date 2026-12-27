/**
 * tests/interfaceViewsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The native window's screens (system/interfaceViews.ts) and its messages.
 *
 *   1. both need the login; a message also needs the CSRF token
 *   2. an unknown screen is refused; one that cannot be read says why
 *   3. a message reaches JARVIS once, as typed
 *   4. refused before JARVIS sees it: empty, too long, exit, not JSON, and
 *      anything while an approval waits ("approve" typed here approves nothing)
 *   5. every screen reads JARVIS's real objects, says when it knows nothing,
 *      and shows what really happened: a task, tool calls, an alert, an answer
 *   6. tool arguments and secrets are not in any screen
 *      the fields are the ones the window reads (interface/tests/views.json)
 *   7. looking changes nothing: no tool runs and no issue, goal or fact appears
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-interface-views-'));
for (const dir of ['memory', 'data', 'logs']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_DATA_ROOT'] = root;
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.chdir(root);
const SECRET = 'gsk_' + 'Y'.repeat(40);
process.env['GROQ_API_KEY'] = SECRET;

const { startControlCenter } = await import('../system/controlCenter.js');
const { jarvisViews, lastJsonLines } = await import('../system/interfaceViews.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail.slice(0, 600)})` : ''}`); failed++; }
}

const token = 'v'.repeat(32);
const sent: string[] = [];
const gate = { waits: false };
const logs: string[] = [];
const cc = await startControlCenter({
  port: 0, token, log: (m) => logs.push(m), tools: { execute: async () => ({ success: true, output: '' }) },
  views: async () => ({ close: () => {}, views: { good: () => ({ n: 1, key: SECRET }), broken: () => { throw new Error('Memory is not ready'); } } }),
  message: { send: async (t) => { sent.push(t); }, approvalWaits: async () => gate.waits },
  shutDown: () => { sent.push('SHUTDOWN'); },
});
const base = `http://127.0.0.1:${cc.port}`;
const signIn = async (b: string) => {
  const r = await fetch(`${b}/api/login`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ token }) });
  return { Cookie: /jcc_session=[^;]+/.exec(r.headers.get('set-cookie') ?? '')?.[0] ?? '', 'X-CSRF-Token': String(((await r.json()) as any).csrf) };
};
const me = await signIn(base);
const view = async (b: string, name: string, headers: Record<string, string>) => {
  const r = await fetch(`${b}/api/view?name=${name}`, { headers });
  const text = await r.text();
  return { status: r.status, text, json: JSON.parse(text) as any };
};
const say = async (body: unknown, headers: Record<string, string> = me, raw?: string) => {
  const r = await fetch(`${base}/api/message`, { method: 'POST', headers: { 'Content-Type': 'application/json', ...headers }, body: raw ?? JSON.stringify(body) });
  return { status: r.status, error: String(((await r.json()) as any).error ?? '') };
};

console.log('\n--- 1. Login ---');
ok('a screen needs the login', (await view(base, 'good', {})).status === 401);
ok('a message needs the login', (await say({ text: 'hello' }, {})).status === 401);
ok('…and the CSRF token', (await say({ text: 'hello' }, { Cookie: me.Cookie })).status === 403);
ok('…and is refused from another site', (await say({ text: 'hello' }, { ...me, Origin: 'https://evil.example' })).status === 403);
ok('JARVIS saw none of these', sent.length === 0);

console.log('\n--- 2. Screens ---');
const good = await view(base, 'good', me);
ok('a screen is read, without secrets', good.json.ok === true && good.json.data.n === 1 && !good.text.includes(SECRET), good.text);
const broken = await view(base, 'broken', me);
ok('one that cannot be read says why', broken.status === 200 && broken.json.ok === false && broken.json.reason === 'Memory is not ready');
for (const name of ['nothing', '__proto__', 'constructor', '']) ok(`"${name}" is no screen`, (await view(base, name, me)).status === 404);

console.log('\n--- 3. A message ---');
ok('it is accepted', (await say({ text: '  open notepad  ' })).status === 202);
ok('JARVIS gets it once, as typed', sent.length === 1 && sent[0] === 'open notepad', JSON.stringify(sent));
ok('the log does not repeat the words', logs.some((l) => /Message from the window \(12 characters\)/.test(l)) && !logs.join('\n').includes('open notepad'));

console.log('\n--- 4. Refused messages ---');
sent.length = 0;
for (const [label, body, status] of [
  ['an empty one', { text: '   ' }, 400], ['only symbols', { text: '\\ ...' }, 400], ['not text', { text: 5 }, 400],
  ['one that is too long', { text: 'a'.repeat(4001) }, 400], ['exit', { text: 'Exit' }, 409], ['quit', { text: 'quit' }, 409],
] as const) ok(`${label}: refused with a reason`, await say(body).then((r) => r.status === status && r.error.length > 10));
ok('not JSON: refused', (await say(null, me, '{')).status === 400);
gate.waits = true;
for (const text of ['approve', 'yes', 'APPROVE 1234', 'open notepad']) ok(`"${text}" while an approval waits: refused`, await say({ text }).then((r) => r.status === 409 && /approval/.test(r.error)));
ok('JARVIS saw none of these', sent.length === 0, JSON.stringify(sent));

console.log('\n--- Stop and shut down ---');
const post = async (p: string, body: unknown, headers: Record<string, string>) =>
  (await fetch(`${base}${p}`, { method: 'POST', headers: { 'Content-Type': 'application/json', ...headers }, body: JSON.stringify(body) })).status;
for (const p of ['/api/stop', '/api/shutdown']) {
  ok(`${p} needs the login and the CSRF token`, await post(p, { sure: true }, {}) === 401 && await post(p, { sure: true }, { Cookie: me.Cookie }) === 403);
}
ok('shutting down needs a clear yes', await post('/api/shutdown', {}, me) === 400 && await post('/api/shutdown', { sure: 'true' }, me) === 400);
await new Promise((r) => setTimeout(r, 300));
ok('nothing happened so far', sent.length === 0, JSON.stringify(sent));
ok('stop is accepted, also while an approval waits, and is only "stop"', await post('/api/stop', { text: 'approve' }, me) === 202 && sent.join() === 'stop', JSON.stringify(sent));
ok('shutting down is accepted and done after the answer', await post('/api/shutdown', { sure: true }, me) === 202 && !sent.includes('SHUTDOWN'));
await new Promise((r) => setTimeout(r, 400));
ok('…once', sent.filter((x) => x === 'SHUTDOWN').length === 1);
await cc.close();

console.log('\n--- 5. The real screens ---');
const NAMES = ['overview', 'conversation', 'voice', 'tasks', 'agents', 'tools', 'browser', 'pc', 'memory', 'goals', 'health', 'approvals', 'notifications', 'activity', 'models'];
const real = await jarvisViews();
ok('all fifteen exist', NAMES.every((n) => n in real.views) && Object.keys(real.views).length === NAMES.length, Object.keys(real.views).join());
const cc2 = await startControlCenter({ port: 0, token, views: async () => real, log: () => {} });
const b2 = `http://127.0.0.1:${cc2.port}`;
const you = await signIn(b2);
const all = async () => {
  const out: Record<string, any> = {};
  for (const n of NAMES) out[n] = await view(b2, n, you);
  return out;
};
let s = await all();
const early = NAMES.filter((n) => !s[n].json.ok);
ok('while JARVIS starts, only the screens of its stores cannot be read', early.sort().join() === 'conversation,goals,memory', JSON.stringify(early.map((n) => s[n].json)));
ok('…and they say so', early.every((n) => /not initialized/i.test(s[n].json.reason)));
ok('the overview shows the rest meanwhile', s.overview.json.data.goals === null && s.overview.json.data.uptimeSeconds >= 0);
ok('nothing known is null, not a guess', s.overview.json.data.task === null && s.overview.json.data.system === null && s.health.json.data.overall === null && s.voice.json.data.engines.hearing === null);
ok('seven specialists', s.agents.json.data.roster.length === 7, JSON.stringify(s.agents.json.data.roster.map((r: any) => r.role)));

const { memoryManager } = await import('../memory/memoryManager.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { taskGraphEngine, TaskGraphBuilder } = await import('../core/taskGraphEngine.js');
const { alertManager } = await import('../self_healing/alertManager.js');
const { actionAuditLog } = await import('../control/actionAuditLog.js');
const { issueStore } = await import('../core/issueStore.js');
const { goalManager } = await import('../core/goalManager.js');
await memoryManager.init();
await goalManager.init();
await memoryManager.addMessage('user', `my key is ${SECRET}`);
await memoryManager.addMessage('assistant', 'Noted, sir.');
toolRegistryV2.register({
  name: 'views_test_tool', description: 'Only for this test', riskLevel: 'low', fallbacks: [],
  meta: { category: 'OBSERVATION', risk: 0, reversible: 'yes', external: 'none', effect: 'Nothing.', output: { format: 'text', description: 'Text' } },
  inputSchema: { fail: { type: 'boolean', description: 'fail', required: false }, text: { type: 'string', description: 'text', required: false } },
  execute: async (a: any) => { if (a.fail) throw new Error('it broke'); return 'fine'; },
} as any);
await toolRegistryV2.execute('views_test_tool', { text: 'PRIVATE-ARGUMENT' });
await toolRegistryV2.execute('views_test_tool', { fail: true, text: 'PRIVATE-ARGUMENT' }).catch(() => {});
const b = new TaskGraphBuilder('make a test file');
b.addTask({ tool: 'views_test_tool', args: { text: 'PRIVATE-ARGUMENT' }, description: 'Run the test tool', maxRetries: 0 });
await taskGraphEngine.execute(b.build(), async () => 'done');
alertManager.raise('warning', 'brain_to_llm', 'views test alert', 'test');
await actionAuditLog.log({ userCommand: 'close notepad', normalizedIntent: 'x', action: 'close_app', target: 'notepad', permissionLevel: 1, riskLevel: 'safe', allowed: true, result: 'success', durationMs: 5 });

const count = () => JSON.stringify([toolRegistryV2.getHistory(500).length, issueStore.all().length, goalManager.listGoals().length, memoryManager.getStats()]);
const before = count();
const { knowSelfPicture } = await import('../core/selfPicture.js');
knowSelfPicture(() => ({ at: Date.now(), parts: [{ id: 'voice', standing: 'blocked' }], tools: [{ name: 'views_test_tool', standing: 'fails', ok: 1, failed: 1, failuresInRow: 1, proof: 'little' }] }));
const { knowScene } = await import('../core/scene.js');
knowScene(() => ({ app: 'chrome', private: false, owner: 'here', fullScreen: true, appSince: Date.now() - 60_000, ownerSince: null, at: Date.now() }));
s = await all();
knowScene(undefined);
knowSelfPicture(undefined);
{
  const m = s.overview.json.data.meters;
  ok('the instruments: measured values, and null for what is not known', (m.cpu === null || m.cpu >= 0) && (m.pc === null || (m.pc.totalMb > 0 && m.pc.freeMb <= m.pc.totalMb))
    && (m.tools === null || (m.tools.worked <= m.tools.total && Number.isInteger(m.tools.failing))) && m.zoneMinutes === -new Date().getTimezoneOffset(), JSON.stringify(m));
}
ok('the picture of now', s.overview.json.data.now.facts.some((f: any) => f.what === 'In front' && f.value === 'chrome, full screen' && f.source === 'JARVIS\'s eyes') && Array.isArray(s.overview.json.data.now.goals), s.overview.text);
ok('what it sees at the PC', s.pc.json.data.seen?.app === 'chrome' && s.pc.json.data.seen.fullScreen === true, s.pc.text);
ok('…also of each tool', s.tools.json.data.tools.find((t: any) => t.name === 'views_test_tool')?.proof === 'little' && s.tools.json.data.tools.find((t: any) => t.name === 'views_test_tool').everFailed === 1);
ok('what the self-aware layer knows', s.health.json.data.mind?.failing.join() === 'views_test_tool' && s.health.json.data.mind.parts[0].name === 'voice', s.health.text);
ok('now every screen can be read', NAMES.every((n) => s[n].json.ok), JSON.stringify(NAMES.filter((n) => !s[n].json.ok).map((n) => [n, s[n].json.reason])));
const chat = s.conversation.json.data.messages;
ok('the conversation, in order', chat.length === 2 && chat[0].from === 'user' && chat[1].text === 'Noted, sir.' && chat[1].at > 0, JSON.stringify(chat));
const task = s.tasks.json.data.tasks[0];
ok('the task with its step, also after it ended', task.goal === 'make a test file' && task.status === 'completed' && task.steps[0].status === 'done' && task.steps[0].description === 'Run the test tool', JSON.stringify(task));
const tool = s.tools.json.data.tools.find((t: any) => t.name === 'views_test_tool');
ok('a tool with its real counts', tool?.calls >= 2 && tool.failures >= 1 && /broke/.test(tool.lastError), JSON.stringify(tool));
ok('tool calls, newest first', s.tasks.json.data.calls[0].ok === false && s.tasks.json.data.calls.at(-1).ok === true, JSON.stringify(s.tasks.json.data.calls));
ok('the alert', s.notifications.json.data.alerts[0].message === 'views test alert' && s.overview.json.data.alerts.length === 1);
ok('the PC action from the log', s.pc.json.data.actions[0]?.action === 'close_app' && s.pc.json.data.actions[0].at > 0, s.pc.text);
ok('the activity holds tools and states', s.activity.json.data.entries.some((e: any) => e.kind === 'tool'));
ok('Chrome is not running here, and is not started', s.browser.json.data.chrome.running === false && s.browser.json.data.obscura.running === false, s.browser.text);

console.log('\n--- The window reads these fields ---');
// interface/tests/views.json is what the Rust tests read. A field renamed or
// removed here must be changed there too, or a screen would silently go empty.
const known = JSON.parse(fs.readFileSync(path.join(repo, 'interface', 'tests', 'views.json'), 'utf8')) as Record<string, unknown>;
const missing = (want: any, have: any, at: string): string[] => {
  if (Array.isArray(want)) return want.length && Array.isArray(have) && have.length ? missing(want[0], have[0], `${at}[]`) : [];
  if (!want || typeof want !== 'object' || !have || typeof have !== 'object') return [];
  return Object.keys(want).flatMap((k) => (k in have ? missing(want[k], have[k], `${at}.${k}`) : [`${at}.${k}`]));
};
for (const n of NAMES) {
  const gone = [...missing(known[n], s[n].json.data, n), ...missing(s[n].json.data, known[n], n)];
  ok(`${n}: the same fields on both sides`, gone.length === 0, gone.join(', '));
}

console.log('\n--- 6. Private things ---');
const everything = NAMES.map((n) => s[n].text).join('\n');
ok('no tool argument', !everything.includes('PRIVATE-ARGUMENT'));
ok('no secret', !everything.includes(SECRET));

console.log('\n--- 7. Looking changes nothing ---');
ok('no tool ran, no issue, goal or fact appeared', count() === before, `${before} → ${count()}`);

console.log('\n--- 8. Reading the end of a log ---');
const log = path.join(root, 'big.jsonl');
fs.writeFileSync(log, Array.from({ length: 4000 }, (_, i) => JSON.stringify({ i, pad: 'x'.repeat(100) })).join('\n') + '\n{"i":"half');
const last = await lastJsonLines(log, 3);
ok('the newest whole lines come first', last.map((l) => l['i']).join() === '3999,3998,3997', JSON.stringify(last.map((l) => l['i'])));
ok('a missing log is empty', (await lastJsonLines(path.join(root, 'none.jsonl'), 3)).length === 0);
const listening = taskGraphEngine.listenerCount('graph_started');
// The real thing: a call that waits for approval is stopped and stays not approved.
console.log('\n--- Stop withdraws a waiting approval ---');
const { approvalGate } = await import('../security/approvalGate.js');
const { sendToJarvis } = await import('../system/interfaceViews.js');
const { orchestrator } = await import('../core/orchestrator.js');
let answer: boolean | undefined;
const calledOff = new AbortController();
(orchestrator as any).currentAbortController = calledOff;
approvalGate.attachConsole();
void (approvalGate as any).ask({ id: 'req-stop', action: 'Delete file', target: 'x', why: '', expectedEffect: '', risk: 3, reversibility: 'no', source: 'cli', strong: false, createdAt: Date.now() }, 30, calledOff.signal).then((a: boolean) => { answer = a; });
await new Promise((r) => setTimeout(r, 50));
ok('a request waits', approvalGate.pendingRequest()?.id === 'req-stop');
await Promise.race([sendToJarvis('stop'), new Promise((r) => setTimeout(r, 8000))]);
await new Promise((r) => setTimeout(r, 50));
ok('stop withdraws it, not approved', answer === false && approvalGate.pendingRequest() === undefined && approvalGate.recentDecisions().at(-1)?.by === 'cancelled', JSON.stringify([answer, approvalGate.recentDecisions().at(-1)]));
await cc2.close();
ok('closing stops listening', taskGraphEngine.listenerCount('graph_started') === listening - 1);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.chdir(os.tmpdir());
try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);

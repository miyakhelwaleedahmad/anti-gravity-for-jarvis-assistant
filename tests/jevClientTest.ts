/**
 * tests/jevClientTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 2 step 1: the Jev 1.13 decision client (core/decisions/jevClient.ts),
 * against a stand-in for OpenRouter's Decisions API (POST /api/alpha/decisions,
 * the official schema reference, 2026-12-04). Jev only advises: every failure
 * is a result the caller falls back from, never an exception or a wait.
 *
 *   1. Off by default; on without a key: nothing is sent.
 *   2. The request: endpoint, Bearer key, model, state, questions, ZDR; no
 *      user, trace or session_id; secrets in the state are redacted.
 *   3. A bad request is refused before sending (keys, criteria, nesting).
 *   4. Answers: noul, choice, score, refusal; usage and cost; recorded.
 *   5. A bad answer (alpha API: the shape may change) is rejected, never guessed.
 *   6. Errors: 400, 401/403/402/404 (paused for the run), 413, 429 (breaker),
 *      503/529 (busy), 500/502/524; the error text is kept, the key never.
 *   7. Time limit, cancel, and the hourly cap.
 */

import * as fs from 'fs';
import * as http from 'http';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-jev-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const KEY = 'sk-or-v1-standin0123456789abcdef0123456789';
const lines: string[] = [];
for (const level of ['log', 'warn', 'error'] as const) {
  const orig = console[level].bind(console);
  console[level] = (...a: unknown[]) => { lines.push(a.map(String).join(' ')); orig(...a); };
}

// The stand-in Decisions API. `reply` decides the next answer.
interface Seen { method: string; url: string; auth: string; body: any }
const seen: Seen[] = [];
let reply: (body: any) => { status: number; json?: unknown; delayMs?: number } = () => ({ status: 200, json: {} });
const server = http.createServer((req, res) => {
  let raw = '';
  req.on('data', (c) => { raw += c; });
  req.on('end', async () => {
    let body: any = null;
    try { body = JSON.parse(raw || 'null'); } catch { /* recorded as null */ }
    seen.push({ method: req.method ?? '', url: req.url ?? '', auth: String(req.headers.authorization ?? ''), body });
    const r = reply(body);
    if (r.delayMs) await sleep(r.delayMs);
    if (res.destroyed) return;
    res.writeHead(r.status, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify(r.json ?? {}));
  });
});
await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
const port = (server.address() as any).port;

const env = (extra: Record<string, string> = {}) => ({
  JARVIS_JEV_ENABLED: 'true',
  JARVIS_JEV_API_KEY: KEY,
  JARVIS_JEV_BASE_URL: `http://127.0.0.1:${port}/api`,
  ...extra,
});

let mod: any = {};
try { mod = await import('../core/decisions/jevClient.js'); } catch (e) { console.error(`  (module not loaded: ${(e as Error).message})`); }
const make = (extra: Record<string, string> = {}, base: Record<string, string> = env()) =>
  (typeof mod.JevClient === 'function' ? new mod.JevClient({ env: { ...base, ...extra } }) : null);
const decide = async (client: any, input: any, opts?: any) => {
  if (!client) return { ok: false, reason: 'module missing', detail: '' };
  try { return await client.decide(input, opts); } catch (e) { return { ok: false, reason: 'threw', detail: (e as Error).message }; }
};

const QUESTIONS = {
  is_bug: { type: 'noul', instructions: 'Is the customer reporting a software defect?', criteria: { true: 'Broken behaviour.', false: 'A question or a feature request.' } },
  team: { type: 'choice', instructions: 'Which team should own this ticket?', criteria: { account: 'Login issues.', frontend: 'Rendering issues.', payments: 'Checkout issues.' } },
  urgency: { type: 'score', instructions: 'How urgent is this?', criteria: ['Can wait', 'This week', 'Blocking now'] },
};
const STATE = { ticket: 'My checkout page shows a blank screen after I click Pay.' };
const GOOD = {
  id: 'gen-dec-1', model: 'typesafe/jev-1.13', provider: 'TypeSafe',
  answers: {
    is_bug: { type: 'noul', noul: 0.93, confidence: 0.8 },
    team: { type: 'choice', choice: 'payments', probabilities: { account: 0.02, frontend: 0.1, payments: 0.88 } },
    urgency: { type: 'score', score: 1.7, probabilities: { '0': 0.05, '1': 0.2, '2': 0.75 }, legend: { '0': 'Can wait', '1': 'This week', '2': 'Blocking now' } },
  },
  usage: { input_tokens: 640, output_tokens: 0, cost: 0.0000269 },
};

console.log('\n=== Jev 1.13 decision client (OpenRouter Decisions API) ===\n');

console.log('--- 1. Off by default ---');
seen.length = 0;
let r: any = await decide(make({}, { JARVIS_JEV_API_KEY: KEY, JARVIS_JEV_BASE_URL: `http://127.0.0.1:${port}/api` }), { state: STATE, questions: QUESTIONS });
ok('1. not enabled: nothing sent, reason "disabled"', r.ok === false && r.reason === 'disabled' && seen.length === 0, JSON.stringify(r));
r = await decide(make({ JARVIS_JEV_API_KEY: '' }), { state: STATE, questions: QUESTIONS });
ok('1. enabled without a key: nothing sent, reason "no_key"', r.ok === false && r.reason === 'no_key' && seen.length === 0, JSON.stringify(r));

console.log('\n--- 2. The request ---');
seen.length = 0;
reply = () => ({ status: 200, json: GOOD });
r = await decide(make(), { state: { ...STATE, note: 'my api_key=abc123secretvalue and sk-proj-ABCDEFGHIJKLMNOPQRSTUVWX' }, questions: QUESTIONS });
const req = seen[0];
ok('2. POST /api/alpha/decisions', req?.method === 'POST' && req?.url === '/api/alpha/decisions', `${req?.method} ${req?.url}`);
ok('2. Bearer key', req?.auth === `Bearer ${KEY}`);
ok('2. model typesafe/jev-1.13 (pinned default)', req?.body?.model === 'typesafe/jev-1.13', req?.body?.model);
ok('2. questions and state sent as given', JSON.stringify(req?.body?.questions) === JSON.stringify(QUESTIONS) && req?.body?.state?.ticket === STATE.ticket);
ok('2. Zero Data Retention asked for by default', req?.body?.provider?.zdr === true, JSON.stringify(req?.body?.provider));
ok('2. no user, trace or session_id', req?.body && !('user' in req.body) && !('trace' in req.body) && !('session_id' in req.body), Object.keys(req?.body ?? {}).join(','));
ok('2. secrets in the state are redacted before sending', !JSON.stringify(req?.body ?? {}).includes('abc123secretvalue') && !JSON.stringify(req?.body ?? {}).includes('ABCDEFGHIJKLMNOPQRSTUVWX'), String(req?.body?.state?.note));
seen.length = 0;
await decide(make({ JARVIS_JEV_ZDR: 'false', JARVIS_JEV_MODEL: 'typesafe/jev-1.14' }), { state: 'plain text state', questions: { q: QUESTIONS.is_bug } });
ok('2. ZDR off: no provider field; the model setting is used; a string state is fine', seen[0]?.body && !('provider' in seen[0].body) && seen[0].body.model === 'typesafe/jev-1.14' && seen[0].body.state === 'plain text state', JSON.stringify(seen[0]?.body ?? {}).slice(0, 160));

console.log('\n--- 3. A bad request is refused before sending ---');
const deep: any = {}; let cur = deep; for (let i = 0; i < 70; i++) { cur.n = {}; cur = cur.n; }
const bad: [string, any][] = [
  ['a key with a space', { 'bad key': QUESTIONS.is_bug }],
  ['a key over 64 characters', { ['k'.repeat(65)]: QUESTIONS.is_bug }],
  ['no questions', {}],
  ['an unknown type', { q: { type: 'box', instructions: 'Where?', criteria: {} } }],
  ['empty instructions', { q: { ...QUESTIONS.is_bug, instructions: ' ' } }],
  ['noul without true/false criteria', { q: { type: 'noul', instructions: 'Yes?', criteria: { yes: 'a' } } }],
  ['choice with one option', { q: { type: 'choice', instructions: 'Which?', criteria: { a: 'only' } } }],
  ['score with one level', { q: { type: 'score', instructions: 'How?', criteria: ['one'] } }],
];
for (const [what, questions] of bad) {
  seen.length = 0;
  r = await decide(make(), { state: STATE, questions });
  ok(`3. ${what}: "invalid_request", not sent`, r.ok === false && r.reason === 'invalid_request' && seen.length === 0, JSON.stringify(r).slice(0, 140));
}
seen.length = 0;
r = await decide(make(), { state: deep, questions: { q: QUESTIONS.is_bug } });
ok('3. a state nested over 64 levels: refused, not sent', r.ok === false && r.reason === 'invalid_request' && seen.length === 0, JSON.stringify(r).slice(0, 140));

console.log('\n--- 4. Answers ---');
reply = () => ({ status: 200, json: GOOD });
r = await decide(make(), { state: STATE, questions: QUESTIONS });
ok('4. ok, with every answer', r.ok === true && Object.keys(r.answers ?? {}).sort().join(',') === 'is_bug,team,urgency', JSON.stringify(r).slice(0, 200));
ok('4. noul', r.answers?.is_bug?.type === 'noul' && r.answers.is_bug.noul === 0.93 && r.answers.is_bug.confidence === 0.8);
ok('4. choice, with probabilities', r.answers?.team?.choice === 'payments' && r.answers.team.probabilities?.payments === 0.88);
ok('4. score, with legend', r.answers?.urgency?.score === 1.7 && r.answers.urgency.legend?.['2'] === 'Blocking now');
ok('4. usage: tokens and cost; model, provider and latency', r.usage?.inputTokens === 640 && r.usage?.outputTokens === 0 && r.usage?.cost === 0.0000269 && r.model === 'typesafe/jev-1.13' && r.provider === 'TypeSafe' && typeof r.latencyMs === 'number', JSON.stringify({ usage: r.usage, model: r.model, provider: r.provider }));
const { usageLog } = await import('../bridge/modelCategories.js');
const last = usageLog().at(-1);
ok('4. the call is recorded in the usage records', last?.model === 'typesafe/jev-1.13' && last?.promptTokens === 640 && last?.ok === true, JSON.stringify(last));
reply = () => ({ status: 200, json: { ...GOOD, answers: { ...GOOD.answers, team: { type: 'refusal' } } } });
r = await decide(make(), { state: STATE, questions: QUESTIONS });
ok('4. a refusal is an answer of its own; the other answers stay usable', r.ok === true && r.answers?.team?.type === 'refusal' && r.answers?.is_bug?.noul === 0.93, JSON.stringify(r.answers ?? {}).slice(0, 160));

console.log('\n--- 5. A bad answer is rejected ---');
const badAnswers: [string, unknown][] = [
  ['noul outside 0–1', { ...GOOD, answers: { ...GOOD.answers, is_bug: { type: 'noul', noul: 1.5 } } }],
  ['a choice that was not offered', { ...GOOD, answers: { ...GOOD.answers, team: { type: 'choice', choice: 'marketing' } } }],
  ['a score beyond N-1', { ...GOOD, answers: { ...GOOD.answers, urgency: { type: 'score', score: 3 } } }],
  ['a missing answer', { ...GOOD, answers: { is_bug: GOOD.answers.is_bug, team: GOOD.answers.team } }],
  ['an unknown answer type', { ...GOOD, answers: { ...GOOD.answers, is_bug: { type: 'maybe', maybe: 1 } } }],
  ['a type that does not match the question', { ...GOOD, answers: { ...GOOD.answers, is_bug: GOOD.answers.team } }],
  ['no usage', { ...GOOD, usage: undefined }],
  ['no answers at all', { model: 'typesafe/jev-1.13', usage: GOOD.usage }],
];
for (const [what, json] of badAnswers) {
  reply = () => ({ status: 200, json });
  r = await decide(make(), { state: STATE, questions: QUESTIONS });
  ok(`5. ${what}: "invalid_answer"`, r.ok === false && r.reason === 'invalid_answer', JSON.stringify(r).slice(0, 140));
}

console.log('\n--- 6. Errors ---');
const err = (status: number, message = `stand-in error ${status}`) => () => ({ status, json: { error: { code: status, message } } });
const errorCases: [number, string, boolean][] = [
  [400, 'invalid_request', false], [401, 'auth', true], [403, 'auth', true], [402, 'payment', true], [404, 'not_found', true],
  [413, 'too_large', false], [503, 'busy', false], [529, 'busy', false], [500, 'server', false], [502, 'server', false], [524, 'server', false],
];
for (const [status, reason, pauses] of errorCases) {
  const client = make();
  reply = err(status);
  seen.length = 0;
  r = await decide(client, { state: STATE, questions: QUESTIONS });
  const first = r;
  reply = () => ({ status: 200, json: GOOD });
  const second: any = await decide(client, { state: STATE, questions: QUESTIONS });
  ok(`6. ${status}: "${reason}", with the error's text${pauses ? '; paused for the run' : '; the next call is sent'}`,
    first.ok === false && first.reason === reason && /stand-in error/.test(first.detail ?? '')
      && (pauses ? second.ok === false && second.reason === 'paused' && seen.length === 1 : second.ok === true && seen.length === 2),
    `${JSON.stringify(first).slice(0, 120)} → ${JSON.stringify(second).slice(0, 80)}`);
}
{
  const client = make();
  reply = err(429);
  seen.length = 0;
  const a: any = await decide(client, { state: STATE, questions: QUESTIONS });
  const b: any = await decide(client, { state: STATE, questions: QUESTIONS });
  const c: any = await decide(client, { state: STATE, questions: QUESTIONS });
  ok('6. 429 twice: "rate_limit", then the breaker is open and the third call is not sent',
    a.reason === 'rate_limit' && b.reason === 'rate_limit' && c.ok === false && c.reason === 'breaker_open' && seen.length === 2, `${a.reason} ${b.reason} ${c.reason}; ${seen.length} sent`);
}
{
  reply = () => ({ status: 401, json: { error: { message: `Invalid key ${KEY}` } } });
  const x: any = await decide(make(), { state: STATE, questions: QUESTIONS });
  ok('6. an error that echoes the key: the key is not kept', x.ok === false && !JSON.stringify(x).includes(KEY), JSON.stringify(x).slice(0, 160));
}

console.log('\n--- 7. Time limit, cancel, hourly cap ---');
reply = () => ({ status: 200, json: GOOD, delayMs: 1_500 });
let t0 = Date.now();
r = await decide(make({ JARVIS_JEV_TIMEOUT_MS: '300' }), { state: STATE, questions: QUESTIONS });
ok('7. no answer within the time limit: "timeout", at the limit', r.ok === false && r.reason === 'timeout' && Date.now() - t0 < 1_200, `${r.reason} after ${Date.now() - t0} ms`);
const ac = new AbortController();
setTimeout(() => ac.abort(), 150);
t0 = Date.now();
r = await decide(make(), { state: STATE, questions: QUESTIONS }, { signal: ac.signal });
ok('7. cancelled by the caller: "aborted", at once', r.ok === false && r.reason === 'aborted' && Date.now() - t0 < 1_200, `${r.reason} after ${Date.now() - t0} ms`);
reply = () => ({ status: 200, json: GOOD });
{
  const client = make({ JARVIS_JEV_MAX_CALLS_PER_HOUR: '2' });
  seen.length = 0;
  const outcomes = [] as string[];
  for (let i = 0; i < 3; i++) { const o: any = await decide(client, { state: STATE, questions: QUESTIONS }); outcomes.push(o.ok ? 'ok' : o.reason); }
  ok('7. hourly cap 2: the third call is "limit" and not sent', outcomes.join(',') === 'ok,ok,limit' && seen.length === 2, `${outcomes.join(',')}; ${seen.length} sent`);
}

console.log('\n--- The key never appears in the log ---');
ok('the key is in no log line', !lines.some((l) => l.includes(KEY)), lines.filter((l) => l.includes(KEY)).join(' | ').slice(0, 160));
ok('no log line holds the state text', !lines.some((l) => l.includes('blank screen after I click Pay')), lines.filter((l) => l.includes('blank screen')).join(' | ').slice(0, 160));

server.close();
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);

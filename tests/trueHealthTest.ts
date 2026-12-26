/**
 * tests/trueHealthTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * JARVIS's health records say what really happened.
 *
 *   1. "The port is open" is not "speech works": the health round every two
 *      minutes marked speech output, tools and memory writing healthy and
 *      wiped out failures. It no longer does, and it still restarts nothing
 *      that it did not restart before.
 *   2. Claude and the backup model report to the health ledger. An answer of
 *      the backup model does not make the main model healthy, and does not
 *      close its issue.
 *   3. The bridge is asked itself whether it listens, not its page on 9001.
 *   4. Vector memory that is not running is not "timed out".
 *
 * Stand-ins for the models and the network; no service is started.
 */

import * as fs from 'fs';
import * as http from 'http';
import type { AddressInfo } from 'net';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-true-health-'));
for (const dir of ['memory', 'data', path.join('data', 'logs'), 'logs']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
process.env['NO_PROXY'] = '127.0.0.1';
let backupAnswers = true;
const server = http.createServer((req, res) => {
  req.resume();
  req.on('end', () => {
    res.setHeader('content-type', 'application/json');
    if (!backupAnswers) { res.statusCode = 500; res.end('{"error":{"message":"broken"}}'); return; }
    res.end(JSON.stringify({ model: 'stand-in', choices: [{ message: { content: 'Hello, sir.' }, finish_reason: 'stop' }] }));
  });
});
await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
process.env['JARVIS_FALLBACK_BASE_URL'] = `http://127.0.0.1:${(server.address() as AddressInfo).port}/v1`;
process.env['JARVIS_FALLBACK_MODEL'] = 'stand-in';
process.env['JARVIS_FALLBACK_API_KEY'] = '';

const { pipelineRegistry } = await import('../self_healing/pipelineRegistry.js');
const { healthChecker } = await import('../self_healing/healthChecker.js');
const { pipelineWatchdog } = await import('../self_healing/pipelineWatchdog.js');
const { selfHealingManager } = await import('../self_healing/selfHealingManager.js');
const { HealthLedger, healthLedger, LEDGER_PIPELINES: P } = await import('../monitoring/healthLedger.js');
const { healthManager } = await import('../monitoring/healthManager.js');
const { IssueStore } = await import('../core/issueStore.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
const { openaiProvider } = await import('../bridge/openaiProvider.js');
const { AnthropicProvider } = await import('../bridge/anthropicProvider.js');
const { llmConfig } = await import('../config/llmconfig.js');
const { getJarvisServiceState } = await import('../perception/jarvisServiceState.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

console.log('\n=== Health records say what really happened ===\n--- 1. The health round ---');
const hc = healthChecker as any;
const quiet = (subsystem: string) => async () => ({ subsystem, pipeline: `test_${subsystem}`, ok: true, latencyMs: 1 });
hc._probeLLM = quiet('LLM'); hc._probeRedis = quiet('Redis'); hc._probeVectorMemory = quiet('Vector');
await (await import('../memory/memoryManager.js')).memoryManager.init();
hc._probeToolRegistry = async () => ({ ...(await Object.getPrototypeOf(hc)._probeToolRegistry.call(hc)), ok: true, error: undefined });
(nodeBridge as any).isListening = () => true;
const speech = () => pipelineRegistry.getPipeline('brain_to_tts');
await healthChecker.runNow();
for (const [name, what] of [['brain_to_tts', 'speech output'], ['tool_execution', 'tools'], ['brain_to_memory', 'memory writing']] as const) {
  ok(`${what}: nothing happened yet, so it is not called healthy`, pipelineRegistry.getPipeline(name).status === 'unknown', pipelineRegistry.getPipeline(name).status);
}
pipelineRegistry.recordSuccess('brain_to_tts');
const spokeAt = speech().lastSuccess;
await new Promise((r) => setTimeout(r, 5));
await healthChecker.runNow();
ok('speech that worked stays healthy, with the time it really worked', speech().status === 'healthy' && speech().lastSuccess === spokeAt, JSON.stringify(speech()));
pipelineRegistry.recordFailure('brain_to_tts', 'reply not played: synthesis_failed');
await healthChecker.runNow();
ok('after a failed reply, an open port does not make speech healthy', speech().status === 'degraded', JSON.stringify(speech()));
ok('…and the last real success is not moved', speech().lastSuccess === spokeAt);

const heals: string[] = [];
(selfHealingManager as any).executeHealAction = async (p: string) => { heals.push(p); };
const watch = () => (pipelineWatchdog as any).checkHealth();
speech(); (pipelineRegistry as any).pipelines.get('brain_to_tts').lastSuccess = Date.now() - 10 * 60_000;
await watch();
ok('one failed reply restarts nothing, as before', heals.length === 0, heals.join());
for (let i = 0; i < 3; i++) pipelineRegistry.recordFailure('brain_to_tts', 'reply not played');
await watch();
ok('three failures within a round restart speech, as before', heals.join() === 'brain_to_tts', heals.join());
pipelineRegistry.recordSuccess('brain_to_tts');
ok('a reply that plays makes it healthy again', speech().status === 'healthy' && speech().failureCount === 0);
heals.length = 0;
for (let i = 0; i < 3; i++) pipelineRegistry.recordFailure('tool_execution', 'x');
await watch();
ok('also when it never worked in this run, as before', heals.join() === 'tool_execution', heals.join());

console.log('\n--- 2. The models ---');
const ledger = new HealthLedger();
const store = new IssueStore(path.join(root, 'repairs'));
store.attachLedger(ledger);
ledger.record(P.llm, false, 'auth: the key was refused');
const issue = () => store.all()[0]!;
ok('(setup) the main model failed, and has an issue', store.all().length === 1 && issue().status === 'OPEN', JSON.stringify(store.all().map((i) => i.status)));
(ledger as any).recordBackup?.(P.llm, true, 'the backup model answered');
let s = ledger.status(P.llm);
ok('the backup model answers: JARVIS can answer, but the main model is not well', s.state === 'degraded' && /backup/.test(s.detail) && /key was refused/.test(s.detail), JSON.stringify(s));
ok('…and its issue stays open', issue().status === 'OPEN' && store.all().length === 1, issue().status);
ledger.record(P.llm, false, 'auth: the key was refused');
(ledger as any).recordBackup?.(P.llm, false, 'the backup model failed');
s = ledger.status(P.llm);
ok('both fail: failing', s.state === 'failing' && s.failuresInRow === 2, JSON.stringify(s));
ledger.record(P.llm, true, 'chat answered');
s = ledger.status(P.llm);
ok('the main model answers again: healthy', s.state === 'healthy', JSON.stringify(s));
(ledger as any).recordBackup?.(P.llm, false, 'the backup model failed');
ok('a backup that fails does not make a good main model ill', ledger.status(P.llm).state === 'healthy');

const last = () => healthLedger.history(P.llm).at(-1) as { ok: boolean; cause: string; backup?: boolean } | undefined;
const ask = { messages: [{ role: 'user', content: 'hello' }] } as any;
healthLedger.clear();
await openaiProvider.chat(ask);
ok('the backup model writes down that it answered, as the backup', last()?.ok === true && last()?.backup === true && /stand-in/.test(last()!.cause), JSON.stringify(last()));
backupAnswers = false;
await openaiProvider.chat(ask).catch(() => undefined);
ok('…and that it failed', last()?.ok === false && last()?.backup === true, JSON.stringify(last()));
const stopped = new AbortController(); stopped.abort();
let before = healthLedger.history(P.llm).length;
await openaiProvider.chat({ ...ask, signal: stopped.signal }).catch(() => undefined);
ok('a cancelled request is not a failure', healthLedger.history(P.llm).length === before);

const answer = { content: [{ type: 'text', text: 'Hello, sir.' }], stop_reason: 'end_turn', model: 'claude-x', usage: { input_tokens: 1, output_tokens: 1 } };
let claude: () => Promise<unknown> = async () => answer;
const stream = () => ({ async *[Symbol.asyncIterator]() { yield { type: 'content_block_delta', delta: { type: 'text_delta', text: 'Hello' } }; await claude(); }, finalMessage: async () => answer });
const p = new AnthropicProvider({}, () => ({ beta: { messages: { create: () => claude(), stream } }, models: { retrieve: async () => ({}) } }) as never);
const claudeAsk = { ...ask, model: 'claude-x' };
const wasPrimary = llmConfig.primary;
const primary = (v: string) => { (llmConfig as { primary: string }).primary = v; };
primary('anthropic');
healthLedger.clear();
await p.chat(claudeAsk);
ok('Claude as the main model writes down that it answered', last()?.ok === true && !last()?.backup && /Claude/.test(last()!.cause), JSON.stringify(last()));
healthLedger.clear();
for await (const _ of p.streamChat(claudeAsk)) { /* read it */ }
ok('…also for a spoken reply', last()?.ok === true && !last()?.backup, JSON.stringify(last()));
claude = async () => { throw new Error('401 invalid key'); };
await p.chat(claudeAsk).catch(() => undefined);
ok('…and that it failed', last()?.ok === false && !last()?.backup, JSON.stringify(last()));
for await (const _ of (async function* () { try { yield* p.streamChat(claudeAsk); } catch { /* expected */ } })()) { /* read it */ }
ok('…also for a spoken reply', healthLedger.status(P.llm).failuresInRow === 2, JSON.stringify(healthLedger.status(P.llm)));
before = healthLedger.history(P.llm).length;
await p.ping('claude-x');
ok('being reachable is not an answer', healthLedger.history(P.llm).length === before);
claude = async () => ({ ...answer, content: [], stop_reason: 'refusal' });
await p.chat(claudeAsk).catch(() => undefined);
ok('declining a request is not a fault of the model', healthLedger.history(P.llm).length === before, JSON.stringify(last()));
primary('gemini');
claude = async () => answer;
await p.chat(claudeAsk);
ok('Claude beside another main model does not speak for it', last()?.ok === true && last()?.backup === true, JSON.stringify(last()));
primary(wasPrimary as string);

console.log('\n--- 3. The bridge ---');
(nodeBridge as any).isListening = () => true;
ok('it listens: online', (await getJarvisServiceState()).nodeBridge === 'online');
const page = http.createServer((_q, r) => { r.end('{}'); });
const got9001 = await new Promise<boolean>((r) => { page.once('error', () => r(false)); page.listen(9001, '127.0.0.1', () => r(true)); });
(nodeBridge as any).isListening = () => false;
ok(`it does not listen: offline, even when ${got9001 ? 'its page on 9001 answers' : 'something else is on 9001'}`, (await getJarvisServiceState()).nodeBridge === 'offline');
page.close();

console.log('\n--- 4. Vector memory ---');
const realFetch = globalThis.fetch;
const vector = async (err: Error) => { globalThis.fetch = (async () => { throw err; }) as never; try { return await (healthManager as any).probeVectorMemory(); } finally { globalThis.fetch = realFetch; } };
let v = await vector(new TypeError('fetch failed', { cause: Object.assign(new Error('connect ECONNREFUSED 127.0.0.1:8000'), { code: 'ECONNREFUSED' }) }));
ok('nothing listens: said to be offline, not timed out', /^offline/.test(v.detail), JSON.stringify(v));
v = await vector(new DOMException('This operation was aborted', 'AbortError'));
ok('no answer in time: timed out', /timed out/.test(v.detail), JSON.stringify(v));

server.close();
console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);

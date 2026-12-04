/**
 * tests/llmStoryTimingTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * scripts/llmStoryTiming.ts measures where the time goes when JARVIS asks the
 * model for a story (owner's PC, 2026-12-04: Gemini missed the 10 s failover
 * limit on 3 stories out of 3). It runs here against a stand-in server.
 *
 *   1. It sends what JARVIS sends: the system prompt, the story instruction,
 *      the sentence, max_tokens 1024, reasoning_effort, streaming with usage.
 *   2. It prints, per model, when the first words came, the total, and the
 *      token counts, thinking tokens included.
 *   3. No answer in time, or an HTTP error: reported as FAILED; the next model
 *      still runs.
 *   4. No API key: nothing is sent. The key is never printed.
 */

import * as http from 'http';
import * as path from 'path';
import { spawn } from 'child_process';
import { fileURLToPath } from 'url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SCRIPT = path.join(ROOT, 'scripts', 'llmStoryTiming.ts');
const KEY = 'stand-in-key-7f3a';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? `\n        ${detail}` : ''}`); failed++; }
}

const requests: { body: any; auth: string }[] = [];
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const server = http.createServer((req, res) => {
  let raw = '';
  req.on('data', (c) => { raw += c; });
  req.on('end', async () => {
    const body = JSON.parse(raw || '{}');
    requests.push({ body, auth: String(req.headers.authorization ?? '') });
    if (body.model === 'missing-model') { res.writeHead(404); res.end('{"error":{"message":"model not found"}}'); return; }
    if (body.model === 'hang-model') { await sleep(3_000); res.end(); return; }
    res.writeHead(200, { 'Content-Type': 'text/event-stream' });
    const slow = body.model === 'slow-model';
    const send = (o: unknown) => res.write(`data: ${JSON.stringify(o)}\n\n`);
    await sleep(slow ? 400 : 50);
    send({ choices: [{ delta: { content: 'A small owl ' } }] });
    await sleep(slow ? 600 : 50);
    send({ choices: [{ delta: { content: 'fell asleep.' }, finish_reason: 'stop' }] });
    send({ choices: [], usage: { prompt_tokens: 2300, completion_tokens: slow ? 820 : 300, completion_tokens_details: { reasoning_tokens: slow ? 500 : 0 } } });
    res.write('data: [DONE]\n\n');
    res.end();
  });
});
await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
const port = (server.address() as any).port;

function run(env: Record<string, string>): Promise<{ out: string; code: number | null }> {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, ['--import', 'tsx', SCRIPT], {
      cwd: ROOT,
      env: {
        ...process.env,
        JARVIS_LLM_PROVIDER: 'gemini',
        GEMINI_API_KEY: KEY,
        GROQ_API_KEY: '',
        ANTHROPIC_API_KEY: '',
        GEMINI_API_URL: `http://127.0.0.1:${port}/v1beta`,
        JARVIS_LLM_REASONING_EFFORT: '',
        JARVIS_OBSIDIAN_VAULT: '',
        ...env,
      },
    });
    let out = '';
    child.stdout.on('data', (d) => { out += d; });
    child.stderr.on('data', (d) => { out += d; });
    const timer = setTimeout(() => child.kill(), 60_000);
    child.on('close', (code) => { clearTimeout(timer); resolve({ out, code }); });
  });
}

console.log('\n=== scripts/llmStoryTiming.ts: where the time goes for a story ===\n');

// 1 and 2: a slow brain model (thinks, first words at 0.4 s, done at 1.0 s) and a quick fast model.
const a = await run({ JARVIS_BRAIN_MODEL: 'slow-model', JARVIS_FAST_MODEL: 'quick-model' });
const sent = requests.map((r) => r.body);
const first = sent[0] ?? {};
const text = JSON.stringify(first.messages ?? []);
ok('1. one request per model', sent.length === 2 && sent[0]?.model === 'slow-model' && sent[1]?.model === 'quick-model', sent.map((b) => b.model).join(', '));
ok('1. JARVIS\'s system prompt, the story instruction and the sentence',
  /You are JARVIS/.test(text) && /The owner asked for a story/.test(text) && /soothing/.test(text) && first.messages?.at(-1)?.content === "I can't sleep, tell me a story", text.slice(0, 300));
ok('1. max_tokens 1024 and reasoning_effort minimal, as JARVIS plans',
  first.max_tokens === 1024 && first.reasoning_effort === 'minimal', `${first.max_tokens} ${first.reasoning_effort}`);
ok('1. streamed with token counts', first.stream === true && first.stream_options?.include_usage === true);
ok('1. the key is sent to the provider', requests[0]?.auth === `Bearer ${KEY}`);
const slowLine = a.out.split('\n').find((l) => l.startsWith('slow-model run 1')) ?? '';
ok('2. the slow model: first words and the total', /first words after 0\.[3-7]s, done after (0\.9|1\.\d)s/.test(slowLine), slowLine);
ok('2. its tokens, thinking included', /2300 in, 820 out, of which 500 thinking/.test(slowLine) && /finish: stop/.test(slowLine), slowLine);
const quickLine = a.out.split('\n').find((l) => l.startsWith('quick-model run 1')) ?? '';
ok('2. the fast model too, with no thinking line', /done after 0\.\ds/.test(quickLine) && /300 out;/.test(quickLine) && !/thinking/.test(quickLine), quickLine);
ok('2. the summary', /Done: 2 of 2 answered/.test(a.out) && a.code === 0, a.out.slice(-200));
ok('4. the key is never printed', !a.out.includes(KEY));

// 3. No answer in time, and an HTTP error.
requests.length = 0;
const b = await run({ JARVIS_BRAIN_MODEL: 'hang-model', JARVIS_FAST_MODEL: 'missing-model', JARVIS_TIMING_LIMIT_MS: '1000' });
ok('3. no answer in time: FAILED, with the limit', /hang-model run 1: FAILED after 1\.\ds: no answer within 1s/.test(b.out), b.out);
ok('3. an HTTP error: FAILED, with the status, and the next model still ran',
  /missing-model run 1: FAILED after \d+\.\ds: HTTP 404/.test(b.out) && requests.length === 2, b.out);
ok('3. the summary counts them', /Done: 0 of 2 answered/.test(b.out), b.out.slice(-200));

// 4. No key.
requests.length = 0;
const c = await run({ GEMINI_API_KEY: '', JARVIS_BRAIN_MODEL: 'slow-model', JARVIS_FAST_MODEL: 'quick-model' });
ok('4. no key: nothing is sent', requests.length === 0 && /No API key/.test(c.out) && c.code === 1, c.out.slice(-300));

server.close();
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);

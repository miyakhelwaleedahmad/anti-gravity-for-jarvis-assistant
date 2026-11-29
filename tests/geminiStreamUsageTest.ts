/**
 * tests/geminiStreamUsageTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * PC run 2026-11-29: every streamed Gemini reply was recorded as
 * "? in / ? out tokens". The Gemini/Groq client (bridge/groqProvider.ts) never
 * asked for token counts in a stream and never read them, so the usage record
 * missed every spoken reply. (Owner request 2026-11-29: "fix these three
 * problems".)
 *
 *   A  a stream asks for its token counts (stream_options.include_usage)
 *   B  Gemini's counts (a "usage" field, sent again on every chunk) reach the
 *      usage record once, from the last chunk; they are not added up
 *   C  Groq's counts (x_groq.usage on an extra last chunk) reach it too
 *   D  two streams at once: each record has its own counts
 *   E  a stream without counts is recorded as unknown, never with the counts
 *      of an earlier stream
 *   F  a server that refuses stream_options (400 naming it) is asked once
 *      more without it, and the reply still streams
 *   G  the client says it reports stream counts
 *
 * A fake OpenAI-compatible server; no network.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-gemini-stream-usage-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);
for (const k of Object.keys(process.env)) if (k.startsWith('JARVIS_MODEL_') || k.startsWith('JARVIS_PROVIDER_')) delete process.env[k];
for (const name of ['GROQ_API_KEY', 'GROQ_API_URL', 'XAI_API_KEY', 'JARVIS_LLM_PROVIDER', 'JARVIS_LLM_REASONING_EFFORT',
  'JARVIS_FALLBACK_BASE_URL', 'JARVIS_FALLBACK_API_KEY', 'JARVIS_FALLBACK_MODEL', 'ANTHROPIC_API_KEY']) process.env[name] = '';
process.env['GEMINI_API_KEY'] = 'AQ.fake-key-for-tests-0123456789abcdef';
process.env['GEMINI_API_URL'] = 'https://generativelanguage.googleapis.com/v1beta';
process.env['JARVIS_BRAIN_MODEL'] = 'gemini-3.5-flash';
process.env['JARVIS_FAST_MODEL'] = 'gemini-3.5-flash-lite';

const { GroqProvider } = await import('../bridge/groqProvider.js');
const { ModelRouter } = await import('../bridge/modelRouter.js');
const { usageLog, clearUsage } = await import('../bridge/modelCategories.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const tick = (ms: number) => new Promise((r) => setTimeout(r, ms));

// ── Fake server: the last user message names the reply script ───────────────
type Script = { chunks: unknown[]; gapMs?: number };
const SCRIPTS: Record<string, Script> = {
  // Gemini: usage on every chunk, the running total; the last one is the reply's.
  gemini: { chunks: [
    { choices: [{ index: 0, delta: { content: 'Yes, ' } }], usage: { prompt_tokens: 40, completion_tokens: 2, total_tokens: 42 } },
    { choices: [{ index: 0, delta: { content: 'sir.' }, finish_reason: 'stop' }], usage: { prompt_tokens: 40, completion_tokens: 5, total_tokens: 45 } },
  ] },
  // Groq: an extra last chunk with no choices, counts under x_groq.usage.
  groq: { chunks: [
    { choices: [{ index: 0, delta: { content: 'Done.' }, finish_reason: 'stop' }] },
    { choices: [], x_groq: { usage: { prompt_tokens: 70, completion_tokens: 7, total_tokens: 77 } } },
  ] },
  slow: { gapMs: 120, chunks: [
    { choices: [{ index: 0, delta: { content: 'slow ' } }] },
    { choices: [{ index: 0, delta: { content: 'reply' } }], usage: { prompt_tokens: 111, completion_tokens: 11, total_tokens: 122 } },
  ] },
  quick: { chunks: [
    { choices: [{ index: 0, delta: { content: 'quick' } }], usage: { prompt_tokens: 222, completion_tokens: 22, total_tokens: 244 } },
  ] },
  none: { chunks: [{ choices: [{ index: 0, delta: { content: 'no counts' } }] }] },
};
let bodies: any[] = [];
/** When set, the first request that carries stream_options is refused with 400. */
let refuseStreamOptions = false;

function sse(script: Script): Response {
  const enc = new TextEncoder();
  const stream = new ReadableStream<Uint8Array>({
    async start(controller) {
      for (const c of script.chunks) {
        if (script.gapMs) await tick(script.gapMs);
        controller.enqueue(enc.encode(`data: ${JSON.stringify(c)}\n\n`));
      }
      controller.enqueue(enc.encode('data: [DONE]\n\n'));
      controller.close();
    },
  });
  return new Response(stream, { status: 200, headers: { 'Content-Type': 'text/event-stream' } });
}

globalThis.fetch = (async (_input: any, init: any = {}) => {
  const body = init.body ? JSON.parse(init.body) : {};
  bodies.push(body);
  if (refuseStreamOptions && body.stream_options) {
    refuseStreamOptions = false;
    return new Response(JSON.stringify([{ error: { code: 400, message: 'Invalid JSON payload received. Unknown name "stream_options": Cannot find field.', status: 'INVALID_ARGUMENT' } }]), { status: 400 });
  }
  const last = String(body.messages?.[body.messages.length - 1]?.content ?? '');
  const name = Object.keys(SCRIPTS).find((k) => last.includes(`[${k}]`)) ?? 'none';
  return sse(SCRIPTS[name]!);
}) as typeof fetch;

function fresh() {
  const P = GroqProvider as any;
  P.isCircuitBroken = false;
  P.consecutive429s = 0;
  const provider = new GroqProvider({ isolatedState: true });
  const r = new ModelRouter('gemini');
  r.registerProvider('gemini', provider as never);
  (r as any).failoverOrder = (name?: string) => (name ? [name] : ['gemini']);
  return { r, provider };
}
let n = 0;
async function read(r: InstanceType<typeof ModelRouter>, script: string, category: 'conversation' | 'planning' = 'conversation') {
  let text = '';
  for await (const piece of r.streamChat({ messages: [{ role: 'user', content: `request ${++n} [${script}]` }], category })) text += piece;
  return text;
}
const records = (category = 'conversation') => usageLog().filter((u) => u.category === category && u.streamed);
const counts = (rs: ReturnType<typeof records>) => JSON.stringify(rs.map((u) => [u.promptTokens, u.completionTokens]));

console.log('\n=== Streamed Gemini/Groq replies keep their token counts ===\n');

console.log('--- A. The stream asks for its counts ---');
{
  bodies = [];
  clearUsage();
  const { r } = fresh();
  const text = await read(r, 'gemini');
  ok('A  the reply streams', text === 'Yes, sir.', JSON.stringify(text));
  ok('A  the request asks for token counts (stream_options.include_usage)', bodies[0]?.stream_options?.include_usage === true, JSON.stringify(bodies[0]?.stream_options));
}

console.log('\n--- B. Gemini counts ---');
{
  clearUsage();
  const { r } = fresh();
  await read(r, 'gemini');
  const rs = records();
  ok('B  one usage record, with counts', rs.length === 1 && rs[0]!.promptTokens !== null, counts(rs));
  ok('B  the counts of the last chunk (40 in / 5 out), not added up', rs.length === 1 && rs[0]!.promptTokens === 40 && rs[0]!.completionTokens === 5, counts(rs));
}

console.log('\n--- C. Groq counts ---');
{
  clearUsage();
  const { r } = fresh();
  const text = await read(r, 'groq');
  const rs = records();
  ok('C  the reply streams', text === 'Done.', JSON.stringify(text));
  ok('C  x_groq.usage reaches the record (70 in / 7 out)', rs.length === 1 && rs[0]!.promptTokens === 70 && rs[0]!.completionTokens === 7, counts(rs));
}

console.log('\n--- D. Two streams at once ---');
{
  clearUsage();
  const { r } = fresh();
  const a = read(r, 'slow', 'conversation');
  await tick(20);
  const b = read(r, 'quick', 'planning');
  const [ta, tb] = await Promise.all([a, b]);
  ok('D  both replies arrive', ta === 'slow reply' && tb === 'quick', `${JSON.stringify(ta)} ${JSON.stringify(tb)}`);
  const ra = records('conversation');
  const rb = records('planning');
  ok('D  the stream that started first and finished last: its own counts (111 / 11)', ra.length === 1 && ra[0]!.promptTokens === 111 && ra[0]!.completionTokens === 11, counts(ra));
  ok('D  the other stream: its own counts (222 / 22)', rb.length === 1 && rb[0]!.promptTokens === 222 && rb[0]!.completionTokens === 22, counts(rb));
}

console.log('\n--- E. A stream without counts ---');
{
  clearUsage();
  const { r } = fresh();
  await read(r, 'gemini');
  clearUsage();
  await read(r, 'none');
  const rs = records();
  ok('E  recorded as unknown, not with the previous stream\'s counts', rs.length === 1 && rs[0]!.promptTokens === null && rs[0]!.completionTokens === null, counts(rs));
}

console.log('\n--- F. A server that refuses stream_options ---');
{
  bodies = [];
  clearUsage();
  refuseStreamOptions = true;
  const { r } = fresh();
  let text = '';
  let error = '';
  try { text = await read(r, 'gemini'); } catch (e) { error = String((e as Error).message ?? e); }
  ok('F  the reply still streams', text === 'Yes, sir.', error || JSON.stringify(text));
  ok('F  asked twice: once with stream_options, once without', bodies.length === 2 && !!bodies[0]?.stream_options && bodies[1]?.stream_options === undefined, JSON.stringify(bodies.map((b) => b.stream_options ?? null)));
}

console.log('\n--- G. Capabilities ---');
{
  const { provider } = fresh();
  ok('G  reportsStreamUsage is true', provider.capabilities().reportsStreamUsage === true);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);

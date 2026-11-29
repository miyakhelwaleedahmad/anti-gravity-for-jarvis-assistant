/**
 * tests/streamUsageConcurrencyTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Tracker "1A follow-ups": AnthropicProvider.lastStreamUsage is per instance,
 * so two Claude streams at once could swap their token counts in the usage
 * record (owner approval 2026-11-29 for bridge/anthropicProvider.ts and
 * bridge/modelRouter.ts). A stream's counts now belong to its own request.
 *
 *   A  two Claude streams at once through the router's default path: A starts
 *      first and finishes last; each usage record has its own counts
 *   B  the same through configured routes (JARVIS_MODEL_<KIND>)
 *   C  two streams that finish at the same moment: both counts are set before
 *      the router reads either, which is when the shared slot swapped them
 *   D  the adapter: each request's counts can be read back for that request;
 *      lastStreamUsage still holds the last finished stream
 *
 * The real Claude adapter with a stand-in API client; no key or network.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-stream-usage-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);
for (const k of Object.keys(process.env)) if (k.startsWith('JARVIS_MODEL_') || k.startsWith('JARVIS_PROVIDER_')) delete process.env[k];
for (const name of ['GROQ_API_KEY', 'GEMINI_API_KEY', 'JARVIS_LLM_PROVIDER', 'JARVIS_FALLBACK_BASE_URL', 'JARVIS_FALLBACK_API_KEY', 'ANTHROPIC_API_KEY']) process.env[name] = '';

const { ModelRouter } = await import('../bridge/modelRouter.js');
const { AnthropicProvider } = await import('../bridge/anthropicProvider.js');
const { usageLog, clearUsage } = await import('../bridge/modelCategories.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const tick = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Set to a promise both streams wait on before their final message, so they finish at the same moment (section C). */
let together: Promise<void> | undefined;
/** A stand-in API client: the user message names the stream ("A" or "B"), which sets its pace and token counts. */
const SCRIPT: Record<string, { pieces: string[]; gapMs: number; usage: { input_tokens: number; output_tokens: number } }> = {
  A: { pieces: ['slow ', 'reply'], gapMs: 150, usage: { input_tokens: 111, output_tokens: 11 } },
  B: { pieces: ['quick'], gapMs: 0, usage: { input_tokens: 222, output_tokens: 22 } },
};
const whichOf = (body: { messages?: Array<{ content?: unknown }> }) => {
  const text = JSON.stringify(body.messages ?? []);
  return text.includes('stream A') ? 'A' : 'B';
};
const fake = {
  models: { retrieve: async (id: string) => ({ id }) },
  beta: { messages: {
    create: async () => { throw new Error('not used'); },
    stream: (body: { messages?: Array<{ content?: unknown }> }) => {
      const s = SCRIPT[whichOf(body)]!;
      return {
        async *[Symbol.asyncIterator]() {
          for (const text of s.pieces) { if (s.gapMs) await tick(s.gapMs); yield { type: 'content_block_delta', delta: { type: 'text_delta', text } }; }
        },
        finalMessage: async () => { if (together) await together; return { stop_reason: 'end_turn', content: [{ type: 'text', text: s.pieces.join('') }], usage: s.usage }; },
      };
    },
  } },
};

function router() {
  const claude = new AnthropicProvider({}, () => fake as never);
  const r = new ModelRouter('anthropic');
  r.registerProvider('anthropic', claude as never);
  // A route names its provider; this one, not JARVIS's own Claude adapter (which has no key here).
  r.registerNamedProvider('anthropic', claude as never);
  (r as any).failoverOrder = (name?: string) => (name ? [name] : ['anthropic']);
  return { r, claude };
}
async function read(r: InstanceType<typeof ModelRouter>, which: 'A' | 'B', category: 'conversation' | 'planning') {
  let text = '';
  for await (const piece of r.streamChat({ model: 'claude-opus-5-5', messages: [{ role: 'user', content: `stream ${which}` }], category })) text += piece;
  return text;
}
const recordOf = (category: string) => usageLog().filter((u) => u.category === category && u.streamed);

console.log('\n=== Each Claude stream keeps its own token counts ===\n');

console.log('--- A. Two streams at once, default path ---');
{
  clearUsage();
  const { r } = router();
  const a = read(r, 'A', 'conversation');
  await tick(20);
  const b = read(r, 'B', 'planning');
  const [ta, tb] = await Promise.all([a, b]);
  ok('A  both replies arrive', ta === 'slow reply' && tb === 'quick', `${JSON.stringify(ta)} ${JSON.stringify(tb)}`);
  const ra = recordOf('conversation');
  const rb = recordOf('planning');
  ok('A  stream A (started first, finished last) is recorded with its own counts (111 / 11)', ra.length === 1 && ra[0]!.promptTokens === 111 && ra[0]!.completionTokens === 11, JSON.stringify(ra.map((u) => [u.promptTokens, u.completionTokens])));
  ok('A  stream B is recorded with its own counts (222 / 22)', rb.length === 1 && rb[0]!.promptTokens === 222 && rb[0]!.completionTokens === 22, JSON.stringify(rb.map((u) => [u.promptTokens, u.completionTokens])));
}

console.log('\n--- B. Two streams at once, configured routes ---');
{
  process.env['JARVIS_MODEL_CONVERSATION'] = 'anthropic:claude-opus-5-5';
  process.env['JARVIS_MODEL_PLANNING'] = 'anthropic:claude-opus-5-5';
  clearUsage();
  const { r } = router();
  const a = read(r, 'A', 'conversation');
  await tick(20);
  const b = read(r, 'B', 'planning');
  const [ta, tb] = await Promise.all([a, b]);
  ok('B  both routed replies arrive', ta === 'slow reply' && tb === 'quick', `${JSON.stringify(ta)} ${JSON.stringify(tb)}`);
  const ra = recordOf('conversation');
  const rb = recordOf('planning');
  ok('B  routed stream A is recorded with its own counts (111 / 11)', ra.length === 1 && ra[0]!.promptTokens === 111 && ra[0]!.completionTokens === 11, JSON.stringify(ra.map((u) => [u.promptTokens, u.completionTokens])));
  ok('B  routed stream B is recorded with its own counts (222 / 22)', rb.length === 1 && rb[0]!.promptTokens === 222 && rb[0]!.completionTokens === 22, JSON.stringify(rb.map((u) => [u.promptTokens, u.completionTokens])));
  delete process.env['JARVIS_MODEL_CONVERSATION'];
  delete process.env['JARVIS_MODEL_PLANNING'];
}

console.log('\n--- C. Two streams that finish at the same moment ---');
{
  clearUsage();
  const { r } = router();
  let release!: () => void;
  together = new Promise<void>((res) => { release = res; });
  const a = read(r, 'A', 'conversation');
  const b = read(r, 'B', 'planning');
  await tick(400);
  release();
  await Promise.all([a, b]);
  together = undefined;
  const ra = recordOf('conversation');
  const rb = recordOf('planning');
  ok('C  stream A: its own counts (111 / 11)', ra.length === 1 && ra[0]!.promptTokens === 111 && ra[0]!.completionTokens === 11, JSON.stringify(ra.map((u) => [u.promptTokens, u.completionTokens])));
  ok('C  stream B: its own counts (222 / 22)', rb.length === 1 && rb[0]!.promptTokens === 222 && rb[0]!.completionTokens === 22, JSON.stringify(rb.map((u) => [u.promptTokens, u.completionTokens])));
}

{
  process.env['JARVIS_MODEL_CONVERSATION'] = 'anthropic:claude-opus-5-5';
  process.env['JARVIS_MODEL_PLANNING'] = 'anthropic:claude-opus-5-5';
  clearUsage();
  const { r } = router();
  let release!: () => void;
  together = new Promise<void>((res) => { release = res; });
  const a = read(r, 'A', 'conversation');
  const b = read(r, 'B', 'planning');
  await tick(400);
  release();
  await Promise.all([a, b]);
  together = undefined;
  const ra = recordOf('conversation');
  const rb = recordOf('planning');
  ok('C  routed stream A: its own counts (111 / 11)', ra.length === 1 && ra[0]!.promptTokens === 111 && ra[0]!.completionTokens === 11, JSON.stringify(ra.map((u) => [u.promptTokens, u.completionTokens])));
  ok('C  routed stream B: its own counts (222 / 22)', rb.length === 1 && rb[0]!.promptTokens === 222 && rb[0]!.completionTokens === 22, JSON.stringify(rb.map((u) => [u.promptTokens, u.completionTokens])));
  delete process.env['JARVIS_MODEL_CONVERSATION'];
  delete process.env['JARVIS_MODEL_PLANNING'];
}

console.log('\n--- D. The adapter ---');
{
  const { claude } = router();
  const reqA = { model: 'claude-opus-5-5', messages: [{ role: 'user' as const, content: 'stream A' }] };
  const reqB = { model: 'claude-opus-5-5', messages: [{ role: 'user' as const, content: 'stream B' }] };
  const drain = async (req: typeof reqA) => { let t = ''; for await (const c of claude.streamChat(req)) t += c; return t; };
  const a = drain(reqA);
  await tick(20);
  await Promise.all([a, drain(reqB)]);
  const of = (claude as unknown as { streamUsageFor?: (r: object) => { promptTokens: number | null } | null | undefined }).streamUsageFor;
  ok('D  the adapter can say which counts belong to which request', typeof of === 'function');
  if (of) {
    ok('D  request A: its own counts', of.call(claude, reqA)?.promptTokens === 111, JSON.stringify(of.call(claude, reqA)));
    ok('D  request B: its own counts', of.call(claude, reqB)?.promptTokens === 222, JSON.stringify(of.call(claude, reqB)));
    ok('D  a request that never streamed: none', of.call(claude, { messages: [] }) === undefined);
  }
  ok('D  lastStreamUsage still holds the last stream to finish (A)', claude.lastStreamUsage?.promptTokens === 111, JSON.stringify(claude.lastStreamUsage));
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);

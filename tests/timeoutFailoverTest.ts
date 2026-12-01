/**
 * tests/timeoutFailoverTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * When a fallback provider is set up, a time-out of the primary goes to the
 * fallback at once instead of being retried twice more.
 *
 * On the owner's PC (2026-11-30) Gemini timed out three times (20 s each)
 * before the fallback, set up that day, answered: 61 s. The network is a
 * stand-in here (a fetch that never answers), and the time limit is 200 ms.
 *
 *   1. with a fallback: the primary is asked once, the fallback answers, and
 *      it takes about one time limit, not three
 *   2. without a fallback: the primary is still tried three times
 *   3. a strict route (one named provider): still three tries
 *   4. a server error (503) with a fallback: unchanged (its retries are short)
 *   5. the same question at the same time, once with and once without a
 *      fallback: the one with a fallback is not joined to the other's retries
 *      (review finding on PR #18: in-flight requests were shared by content only)
 */

process.env['JARVIS_LLM_PROVIDER'] = 'groq';
process.env['GROQ_API_KEY'] = 'test-not-a-real-key';
process.env['JARVIS_LLM_TIMEOUT_MS'] = '200';

const { ModelRouter } = await import('../bridge/modelRouter.js');
const { GroqProvider } = await import('../bridge/groqProvider.js');
import type { ILLMProvider, ILLMRequest, ILLMResponse } from '../bridge/llmTypes.js';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

// The network: every request either never answers (until aborted) or answers 503.
let mode: 'hang' | '503' = 'hang';
let fetches = 0;
(globalThis as any).fetch = (_url: string, init: { signal?: AbortSignal }) => {
  fetches++;
  if (mode === '503') return Promise.resolve(new Response('{"error":{"message":"high demand"}}', { status: 503 }));
  return new Promise((_, reject) => {
    const abort = () => reject(init.signal?.reason ?? new Error('aborted'));
    if (init.signal?.aborted) abort();
    init.signal?.addEventListener('abort', abort);
  });
};

function backup(): ILLMProvider & { calls: number; isConfigured(): boolean } {
  return {
    calls: 0,
    isConfigured: () => true,
    async chat(_req: ILLMRequest): Promise<ILLMResponse> {
      (this as { calls: number }).calls++;
      return { content: 'answer from the backup' };
    },
  };
}

let n = 0;
const req = (): ILLMRequest => ({ messages: [{ role: 'user', content: `question ${++n}` }], category: 'planning' });

console.log('\n=== A time-out goes to the fallback at once ===\n');

{
  const router = new ModelRouter('groq');
  const spare = backup();
  router.registerProvider('groq', new GroqProvider());
  router.registerProvider('openai', spare);
  fetches = 0; mode = 'hang';
  const t0 = Date.now();
  const res = await router.chat(req());
  const ms = Date.now() - t0;
  ok('1. the fallback answered', res.content === 'answer from the backup', res.content);
  ok('1. the primary was asked once', fetches === 1, `${fetches} request(s)`);
  ok('1. about one time limit, not three', ms < 500, `${ms} ms`);
}

{
  const router = new ModelRouter('groq');
  router.registerProvider('groq', new GroqProvider());
  // A new router also has the real fallback client: on a PC whose .env sets
  // JARVIS_FALLBACK_* it is configured, and this would not be "no fallback"
  // (owner's PC, 2026-12-01). A stand-in that is not configured replaces it.
  router.registerProvider('openai', { isConfigured: () => false, chat: async () => { throw new Error('not configured'); } } as any);
  fetches = 0; mode = 'hang';
  let err = '';
  try { await router.chat(req()); } catch (e) { err = (e as Error).message; }
  ok('2. no fallback: three tries', fetches === 3, `${fetches} request(s); ${err.slice(0, 80)}`);
}

{
  const router = new ModelRouter('groq');
  const spare = backup();
  router.registerProvider('groq', new GroqProvider());
  router.registerProvider('openai', spare);
  fetches = 0; mode = 'hang';
  try { await router.chat(req(), 'groq'); } catch { /* expected: the named provider failed */ }
  ok('3. one named provider: three tries, no fallback', fetches === 3 && spare.calls === 0, `${fetches} request(s), backup ${spare.calls}`);
}

{
  const router = new ModelRouter('groq');
  const spare = backup();
  router.registerProvider('groq', new GroqProvider());
  router.registerProvider('openai', spare);
  fetches = 0; mode = '503';
  const res = await router.chat(req());
  ok('4. 503 with a fallback: three tries, then the fallback', fetches === 3 && res.content === 'answer from the backup', `${fetches} request(s)`);
}

{
  const router = new ModelRouter('groq');
  const spare = backup();
  router.registerProvider('groq', new GroqProvider());
  router.registerProvider('openai', spare);
  fetches = 0; mode = 'hang';
  const same = req();
  const named = router.chat({ ...same }, 'groq').catch(() => 'failed');   // no fallback: three tries
  await new Promise((r) => setTimeout(r, 20));
  const t0 = Date.now();
  const res = await router.chat({ ...same });                              // with a fallback
  const ms = Date.now() - t0;
  ok('5. with a fallback: answered after about one limit', res.content === 'answer from the backup' && ms < 500, `${ms} ms; ${res.content}`);
  await named;
  ok('5. the named one still tried three times', fetches === 4, `${fetches} request(s) in total (3 + 1)`);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);

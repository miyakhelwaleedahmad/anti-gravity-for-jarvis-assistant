/**
 * tests/failoverTimeoutTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * With a backup provider after it, the primary's attempt has a shorter limit
 * (JARVIS_LLM_FAILOVER_TIMEOUT_MS), so the backup answers sooner.
 *
 * On the owner's PC (2026-12-03) Gemini was given its full 20 s
 * (JARVIS_LLM_TIMEOUT_MS=20000) before the backup answered: 29 s in all. The
 * network is a stand-in (a request that never answers); the limits here are
 * 1000 ms (normal) and 200 ms (with a backup).
 *
 *   1. the setting: default 10 s; never longer than the normal limit; 0 = off
 *      (the normal limit); not a number → the default
 *   2. with a backup: the primary gives up after the shorter limit, the backup
 *      answers, and the log names the limit that applied
 *   3. without a backup: the normal limit, three tries, as before
 */

process.env['JARVIS_LLM_PROVIDER'] = 'groq';
process.env['GROQ_API_KEY'] = 'test-not-a-real-key';
process.env['JARVIS_LLM_TIMEOUT_MS'] = '1000';
process.env['JARVIS_LLM_FAILOVER_TIMEOUT_MS'] = '200';

const timing: any = await import('../config/llmTiming.js');
const { ModelRouter } = await import('../bridge/modelRouter.js');
const { GroqProvider } = await import('../bridge/groqProvider.js');
import type { ILLMProvider, ILLMRequest, ILLMResponse } from '../bridge/llmTypes.js';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

console.log('\n=== With a backup, the primary gets a shorter limit ===\n');

// 1. The setting.
const f = (env: Record<string, string>) => (typeof timing.llmFailoverTimeoutMs === 'function' ? timing.llmFailoverTimeoutMs(env) : undefined);
ok('1. default: 10 s', f({ JARVIS_LLM_TIMEOUT_MS: '20000' }) === 10_000, String(f({ JARVIS_LLM_TIMEOUT_MS: '20000' })));
ok('1. never longer than the normal limit', f({ JARVIS_LLM_TIMEOUT_MS: '5000' }) === 5_000, String(f({ JARVIS_LLM_TIMEOUT_MS: '5000' })));
ok('1. as set', f({ JARVIS_LLM_TIMEOUT_MS: '20000', JARVIS_LLM_FAILOVER_TIMEOUT_MS: '8000' }) === 8_000);
ok('1. 0 = off: the normal limit', f({ JARVIS_LLM_TIMEOUT_MS: '20000', JARVIS_LLM_FAILOVER_TIMEOUT_MS: '0' }) === 20_000);
ok('1. not a number: the default', f({ JARVIS_LLM_TIMEOUT_MS: '20000', JARVIS_LLM_FAILOVER_TIMEOUT_MS: 'soon' }) === 10_000);

// The network: every request never answers (until aborted).
let fetches = 0;
(globalThis as any).fetch = (_url: string, init: { signal?: AbortSignal }) => {
  fetches++;
  return new Promise((_, reject) => {
    const abort = () => reject(init.signal?.reason ?? new Error('aborted'));
    if (init.signal?.aborted) abort();
    init.signal?.addEventListener('abort', abort);
  });
};
const warnings: string[] = [];
const warn = console.warn;
console.warn = (...a: unknown[]) => { warnings.push(a.map(String).join(' ')); warn(...a); };

let n = 0;
const req = (): ILLMRequest => ({ messages: [{ role: 'user', content: `question ${++n}` }], category: 'planning' });

// 2. With a backup.
{
  const router = new ModelRouter('groq');
  let backupCalls = 0;
  const spare: ILLMProvider & { isConfigured(): boolean } = {
    isConfigured: () => true,
    async chat(): Promise<ILLMResponse> { backupCalls++; return { content: 'answer from the backup' }; },
  };
  router.registerProvider('groq', new GroqProvider());
  router.registerProvider('openai', spare);
  fetches = 0; warnings.length = 0;
  const t0 = Date.now();
  const res = await router.chat(req());
  const ms = Date.now() - t0;
  ok('2. the backup answered', res.content === 'answer from the backup' && backupCalls === 1, res.content);
  ok('2. after the shorter limit (about 200 ms), not the normal one (1000 ms)', ms < 700, `${ms} ms`);
  ok('2. the log names the limit that applied', warnings.some((w) => /timed out after 200ms/.test(w)), warnings.find((w) => /timed out/.test(w)) ?? 'no time-out line');
}

// 3. Without a backup.
{
  const router = new ModelRouter('groq');
  router.registerProvider('groq', new GroqProvider());
  router.registerProvider('openai', { isConfigured: () => false, chat: async () => { throw new Error('not configured'); } } as any);
  fetches = 0; warnings.length = 0;
  const t0 = Date.now();
  try { await router.chat(req()); } catch { /* expected: no answer */ }
  const ms = Date.now() - t0;
  ok('3. no backup: the normal limit, three tries', fetches === 3 && ms >= 2_900, `${fetches} request(s), ${ms} ms`);
  ok('3. …and the log says 1000ms', warnings.some((w) => /timed out after 1000ms/.test(w)), warnings.find((w) => /timed out/.test(w)) ?? 'no time-out line');
}

console.warn = warn;
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);

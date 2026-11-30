/**
 * tests/llmStatusOrderTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * GitHub windows check, PR #16, 2026-11-30: providerHealthTest section 5
 * failed once ("… and shown as a model problem"). A ping succeeded and the
 * next one failed in the same millisecond; llmStatus counted the failure only
 * when its timestamp was newer than the success, so the dashboard read
 * "online". Run record: ai_workflows/runs/2026-11-30_llm-status-same-millisecond/.
 *
 * Date.now() is held at one value, so every record has the same timestamp:
 *   1. success, then failure: the failure is shown
 *   2. failure, then success: online
 *   3. fallback, then success: online (the fallback notice is gone)
 *   4. success, then fallback: the fallback notice is shown
 */
process.env['JARVIS_LLM_PROVIDER'] = 'gemini';
process.env['GEMINI_API_KEY'] = 'AQ.fake-gemini-key-for-tests-0123456789';
process.env['JARVIS_BRAIN_MODEL'] = 'gemini-3.5-flash';
process.env['JARVIS_FAST_MODEL'] = 'gemini-3.5-flash-lite';

const { LLMStatusTracker } = await import('../bridge/llmStatus.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const realNow = Date.now;
const T = realNow();
Date.now = () => T;
const modelError = { message: 'gemini-3.5-flash-lite is not offered by the provider (JARVIS_FAST_MODEL)', code: 'MODEL_NOT_FOUND' };

console.log('\n=== LLM status: records in the same millisecond keep their order ===\n');
try {
  {
    const s = new LLMStatusTracker();
    s.recordSuccess('probe');
    const kind = s.recordFailure(modelError, 'probe').kind;
    const h = s.health(T);
    ok('1. success then failure: the failure is shown', h.status !== 'online', `${kind}; ${h.status}: ${h.detail}`);
  }
  {
    const s = new LLMStatusTracker();
    s.recordFailure(modelError, 'probe');
    s.recordSuccess('probe');
    const h = s.health(T);
    ok('2. failure then success: online', h.status === 'online', `${h.status}: ${h.detail}`);
  }
  {
    const s = new LLMStatusTracker();
    s.recordFallback('gemini', 'groq', 'server error 503');
    s.recordSuccess('request');
    const h = s.health(T);
    ok('3. fallback then success: online, no fallback notice', h.status === 'online' && !/answered by/.test(h.detail), `${h.status}: ${h.detail}`);
  }
  {
    const s = new LLMStatusTracker();
    s.recordSuccess('request');
    s.recordFallback('gemini', 'groq', 'server error 503');
    const h = s.health(T);
    ok('4. success then fallback: the fallback notice is shown', h.status === 'degraded' && /answered by/.test(h.detail), `${h.status}: ${h.detail}`);
  }
} finally {
  Date.now = realNow;
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);

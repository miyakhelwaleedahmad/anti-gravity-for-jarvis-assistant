/**
 * tests/overallStatusDegradedTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A busy language model is "degraded", and so is the system; only a model that
 * cannot work at all (no key, key refused, model missing) makes it "offline".
 *
 * On the owner's PC (2026-11-30) Gemini answered 503 "high demand". Every
 * service was up and the LLM line showed ◐ (degraded), yet the dashboard said
 * "System: OFFLINE": the overall rule treated any LLM state other than
 * "online" as offline. The model provider is a stand-in here (no network).
 *
 *   1. all required services up: online
 *   2. LLM busy (503 server error): degraded, not offline
 *   3. LLM failed and the fallback provider answered: degraded, not offline
 *   4. LLM key refused (401): offline
 *   5. LLM did not answer in time: degraded, not offline
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-overall-degraded-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
process.env['JARVIS_LLM_PROVIDER'] = 'groq';
process.env['GROQ_API_KEY'] = 'test-not-a-real-key';

const { healthManager } = await import('../monitoring/healthManager.js');
const { llmStatus } = await import('../bridge/llmStatus.js');
const { groqProvider } = await import('../bridge/groqProvider.js');
const { registerAllTools } = await import('../core/tools/index.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const hm = healthManager as any;
// Memory services healthy; this test is about the overall rule.
hm.probeRedis = async () => ({ name: 'redis', status: 'online', detail: 'stand-in', checkedAt: Date.now() });
hm.probeVectorMemory = async () => ({ name: 'vector_memory', status: 'online', detail: 'stand-in', checkedAt: Date.now() });
// No network: a ping would only run when the last check is stale; each case records a fresh one.
(groqProvider as any).ping = async () => { throw new Error('no network in this test'); };
registerAllTools();

function httpError(status: number, message: string): Error {
  return Object.assign(new Error(message), { status });
}

async function caseWith(setup: () => void): Promise<{ overall: string; llm: string }> {
  llmStatus.reset();
  hm.llmCheck = null;
  llmStatus.recordSuccess('probe');
  setup();
  const snap = await healthManager.probe();
  return { overall: snap.overallStatus, llm: `${snap.services.llm?.status}: ${snap.services.llm?.detail}` };
}

console.log('\n=== Overall status: a busy LLM is degraded, not offline ===\n');

let r = await caseWith(() => { /* the success above only */ });
ok('1. all required services up: online', r.overall === 'online', `${r.overall}; llm=${r.llm}`);

r = await caseWith(() => { llmStatus.recordFailure(httpError(503, 'This model is currently experiencing high demand.')); });
ok('2. LLM busy (503): degraded', r.overall === 'degraded', `${r.overall}; llm=${r.llm}`);

r = await caseWith(() => {
  llmStatus.recordFailure(httpError(503, 'high demand'));
  llmStatus.recordFallback('groq', 'openai', '503 high demand');
});
ok('3. fallback answered: degraded', r.overall === 'degraded', `${r.overall}; llm=${r.llm}`);

r = await caseWith(() => { llmStatus.recordFailure(httpError(401, 'invalid api key')); });
ok('4. LLM key refused (401): offline', r.overall === 'offline', `${r.overall}; llm=${r.llm}`);

r = await caseWith(() => { llmStatus.recordFailure(new Error('LLM_TIMEOUT: timed out after 20000ms')); });
ok('5. LLM did not answer in time: degraded', r.overall === 'degraded', `${r.overall}; llm=${r.llm}`);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);

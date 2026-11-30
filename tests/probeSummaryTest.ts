/**
 * tests/probeSummaryTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-11-30: every start printed "[HealthChecker] ✅ Probes
 * complete: 5 OK, 1 failed." while the only "failed" probe was the vector
 * model still loading. Run record: ai_workflows/runs/2026-11-30_probe-summary-loading/.
 *
 *   1. a loading probe is counted as loading, not failed
 *   2. a probe that is not running on purpose is not counted as OK
 *   3. a real failure is still counted as failed
 *
 * Stand-in probes; nothing is contacted.
 */
const { healthChecker } = await import('../self_healing/healthChecker.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const hc = healthChecker as any;
const result = (subsystem: string, extra: Record<string, unknown>) => async () => ({ subsystem, pipeline: `test_${subsystem}`, latencyMs: 1, ...extra });
const lines: string[] = [];
const realLog = console.log;
async function summaryWith(probes: Record<string, unknown>): Promise<string> {
  for (const [name, value] of Object.entries(probes)) hc[name] = value;
  lines.length = 0;
  console.log = (...args: unknown[]) => { lines.push(args.map(String).join(' ')); };
  try { await healthChecker.runNow(); } finally { console.log = realLog; }
  return lines.find((l) => l.includes('Probes complete')) ?? '(no summary line)';
}

console.log('\n=== Health summary: loading is not failed ===\n');

let line = await summaryWith({
  _probeLLM: result('LLM', { ok: true }),
  _probeRedis: result('Redis', { ok: true }),
  _probeVectorMemory: result('Vector Memory', { ok: false, loading: true, error: 'embedding model loading (10 s)' }),
  _probeMemoryManager: result('MemoryManager', { ok: true }),
  _probeToolRegistry: result('ToolRegistry', { ok: true }),
  _probeNodeBridge: result('NodeBridge', { ok: true }),
});
ok('1. a loading model is not counted as failed', /5 OK, 0 failed/.test(line) && /1 still loading/.test(line), line);

line = await summaryWith({
  _probeVectorMemory: result('Vector Memory', { ok: true, inactive: true, error: 'not running (lexical search fallback)' }),
});
ok('2. a service not running on purpose is not counted as OK', /5 OK, 0 failed/.test(line) && /1 not running/.test(line), line);

line = await summaryWith({
  _probeVectorMemory: result('Vector Memory', { ok: false, error: 'service down' }),
});
ok('3. a real failure is still counted as failed', /5 OK, 1 failed\./.test(line), line);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);

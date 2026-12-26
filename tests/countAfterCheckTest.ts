/**
 * tests/countAfterCheckTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A call counts as a success only after its effect was checked. The registry
 * used to record "<tool> ran" before the check: a tool that said "done" and
 * did nothing added a success to its numbers, closed its own open issue, and
 * the failed check then reopened that issue as a new recurrence.
 *
 * Stand-in tools; the real registry, health ledger and issue store.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-count-check-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;

const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { issueStore } = await import('../core/issueStore.js');
const { healthLedger } = await import('../monitoring/healthLedger.js');
issueStore.attachLedger(healthLedger);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

type Check = 'verified' | 'failed' | 'unverifiable';
const check: Record<string, Check> = {};
function tool(name: string, body: () => Promise<string>, over: Record<string, unknown> = {}): void {
  toolRegistryV2.register({
    name, description: 'test', riskLevel: 'low', inputSchema: {}, fallbacks: [],
    meta: { category: 'INFORMATION', risk: 1, reversible: 'yes', external: 'none', effect: 'test', output: { format: 'text', description: 'test' } },
    execute: body,
    verify: async () => ({ status: check[name] ?? 'verified', evidence: check[name] === 'failed' ? 'nothing changed' : 'it is there' }),
    ...over,
  } as any);
}
const heard: string[] = [];
toolRegistryV2.onCall((c) => heard.push(`${c.tool}:${c.success ? 'ok' : 'failed'}`));
const outcomes: string[] = [];
healthLedger.on('outcome', (o: { ok: boolean; cause: string }) => outcomes.push(`${o.ok ? 'ok' : 'failed'} ${o.cause}`));
const history = (name: string) => toolRegistryV2.getHistory(200).filter((h) => h.tool === name);
const metrics = (name: string) => toolRegistryV2.getMetrics(name)[0]!;
const issues = (name: string) => issueStore.all().filter((i) => i.tool === name);

console.log('\n=== A success counts after its check ===\n--- 1. The tool says done, the check finds nothing ---');
let calls = 0;
tool('t_claims', async () => { calls++; return 'Done.'; });
check['t_claims'] = 'failed';
let r = await toolRegistryV2.execute('t_claims', {});
ok('the call fails, as before', !r.success && r.error === 'VERIFICATION_FAILED' && calls === 1, JSON.stringify(r));
ok('it is written down once, as a failure', history('t_claims').length === 1 && history('t_claims')[0]!.success === false, JSON.stringify(history('t_claims')));
ok('…with the reason', /^VERIFICATION_FAILED: nothing changed/.test(history('t_claims')[0]?.error ?? ''), history('t_claims')[0]?.error);
let m = metrics('t_claims');
ok('the numbers of the tool say so', m.totalCalls === 1 && m.successCount === 0 && m.failureCount === 1 && !m.lastSuccessAt, JSON.stringify(m));
ok('the trace and the health record hear no success', !heard.includes('t_claims:ok') && !outcomes.some((o) => o.startsWith('ok t_claims')), `${heard} | ${outcomes}`);
ok('there is one open issue', issues('t_claims').length === 1 && issues('t_claims')[0]!.status === 'OPEN', JSON.stringify(issues('t_claims').map((i) => i.status)));

await toolRegistryV2.execute('t_claims', {});
const issue = issues('t_claims')[0]!;
ok('the same again: the issue was never called solved', issue.recurrenceCount === 0 && issue.occurrenceCount === 2
  && !issue.history.some((h) => h.to === 'RESOLVED' || h.to === 'REOPENED'), JSON.stringify({ n: issue.occurrenceCount, again: issue.recurrenceCount, h: issue.history.map((h) => h.to) }));
for (let i = 0; i < 3; i++) await toolRegistryV2.execute('t_claims', {});
ok('five failed checks in a row mark the tool as degraded', metrics('t_claims').degraded && metrics('t_claims').consecutiveFailures === 5, JSON.stringify(metrics('t_claims')));

console.log('\n--- 2. The check confirms it ---');
check['t_claims'] = 'verified';
r = await toolRegistryV2.execute('t_claims', {});
m = metrics('t_claims');
ok('one success, and the tool has recovered', r.success && m.successCount === 1 && m.totalCalls === 6 && !m.degraded && m.consecutiveFailures === 0, JSON.stringify(m));
ok('now the issue is solved', issues('t_claims')[0]!.status === 'RESOLVED', issues('t_claims')[0]!.status);
ok('the time of the tool itself is kept', history('t_claims').every((h) => h.durationMs >= 0) && history('t_claims').length === 6);

console.log('\n--- 3. A check that cannot be made, and a tool without one ---');
tool('t_unsure', async () => 'Done.');
check['t_unsure'] = 'unverifiable';
r = await toolRegistryV2.execute('t_unsure', {});
ok('what cannot be checked counts as before', r.success && metrics('t_unsure').successCount === 1 && history('t_unsure').length === 1);
tool('t_plain', async () => 'Done.', { verify: undefined });
r = await toolRegistryV2.execute('t_plain', {});
ok('a tool without a check counts as before', r.success && metrics('t_plain').successCount === 1 && history('t_plain').length === 1);
tool('t_error', async () => 'Error: no such thing');
r = await toolRegistryV2.execute('t_error', {});
ok('a reported error is one failure, as before', !r.success && metrics('t_error').failureCount === 1 && history('t_error').length === 1);

console.log('\n--- 4. Tries and fallbacks ---');
let tries = 0;
tool('t_retry', async () => { if (++tries < 3) throw new Error('not yet'); return 'Done.'; }, { retryPolicy: { maxRetries: 2, baseDelayMs: 1 } });
r = await toolRegistryV2.execute('t_retry', {});
ok('two failed tries, then one success, in that order', r.success && history('t_retry').map((h) => h.success).join() === 'false,false,true' && history('t_retry')[2]!.attemptNumber === 2,
  JSON.stringify(history('t_retry')));
tool('t_spare', async () => 'Done.');
tool('t_first', async () => 'Error: broken', { fallbacks: ['t_spare'] });
check['t_spare'] = 'failed';
r = await toolRegistryV2.execute('t_first', {});
const spareRan = history('t_spare').length > 0;
ok('(setup) the fallback ran', spareRan, JSON.stringify(r));
ok('a failed check of the fallback is the fallback\'s failure', !r.success && history('t_spare').length === 1 && metrics('t_spare').failureCount === 1 && metrics('t_spare').successCount === 0
  && metrics('t_first').failureCount === 1, JSON.stringify([metrics('t_first'), metrics('t_spare')]));

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);

/**
 * tests/registryFailedCheckDetailsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A9 (PR 2 review, owner-approved 2026-12-19): when a tool's check fails, the
 * registry answers with one sentence and VERIFICATION_FAILED. It used to drop
 * the tool's own output then, so a caller lost its structured result (which
 * process of a stopped server still ran). The output is now kept, redacted as
 * before, in `details`. Run record:
 * ai_workflows/runs/2026-12-17_dev-tool-safety/a9-failed-check-details.md.
 *
 *   1. a failed check keeps the tool's output in `details`
 *   2. the sentence, success: false, VERIFICATION_FAILED and the failed
 *      verification are unchanged
 *   3. a secret in the tool's output is redacted in `details` too
 *   4. a verified or unverifiable result carries no `details`
 *
 * The tools are stand-ins registered here. No network.
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-failed-details-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');

const SECRET = `sk-${'A1b2C3d4E5'.repeat(3)}`;
const body = { did: 'stopped 1 server', stops: [{ pid: 4242, stillRunning: [4243], processes: [{ pid: 4243, role: 'tracked', terminated: 'running' }] }], note: `key ${SECRET}` };
const stand = (name: string, status: 'failed' | 'verified' | 'unverifiable') => ({
  name,
  description: `stand-in (${status})`,
  riskLevel: 'low' as const,
  inputSchema: {},
  fallbacks: [],
  execute: async () => JSON.stringify(body),
  verify: async () => ({ status, evidence: status === 'failed' ? 'process 4243 is still running' : 'checked' }),
});
for (const s of ['failed', 'verified', 'unverifiable'] as const) toolRegistryV2.register(stand(`a9_${s}`, s) as any);

console.log('\n=== A9: a failed check keeps the tool\'s own result ===');
const f = await toolRegistryV2.execute('a9_failed', {});
const details: string | undefined = (f as any).details;
let parsed: any;
try { parsed = JSON.parse(details ?? ''); } catch { /* reported below */ }
ok('1. a failed check keeps the tool\'s output in details', typeof details === 'string' && parsed?.stops?.[0]?.processes?.[0]?.terminated === 'running' && parsed?.stops?.[0]?.stillRunning?.[0] === 4243, String(details).slice(0, 160));
ok('2. the sentence, success, error and verification are unchanged', f.success === false && f.error === 'VERIFICATION_FAILED' && f.verification?.status === 'failed'
  && f.output === 'a9_failed reported success, but the check found that process 4243 is still running.', `${f.output} | ${f.error} | ${f.verification?.status}`);
ok('3. a secret in the tool\'s output is redacted in details too', typeof details === 'string' && !details.includes(SECRET) && !f.output.includes(SECRET), String(details).slice(0, 200));
const v = await toolRegistryV2.execute('a9_verified', {});
const u = await toolRegistryV2.execute('a9_unverifiable', {});
ok('4. a verified or unverifiable result carries no details (its output is the tool\'s own)', v.success && (v as any).details === undefined && u.success && (u as any).details === undefined, `${(v as any).details} ${(u as any).details}`);

// Leave the folder before removing it (Windows refuses to remove the current folder: EBUSY, CI 2026-12-19).
process.chdir(os.tmpdir());
try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* a temp folder; the OS cleans it */ }
console.log(`\n=== ${passed} passed, ${failed} failed ===`);
process.exit(failed ? 1 : 0);
